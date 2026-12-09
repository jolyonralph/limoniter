//! Who is in a team. Each entry holds a member's name, colour, time zone and public key, and is signed: the one who
//! made the team signs their own; everyone else's carries their inviter's signature of the invite's one-time token
//! (the ticket) and their own signature binding their key to that token. So any copy can check the whole roster back
//! to the team's maker, and an invite lets in one person only.

use crate::conversions::{base64_decode, base64_encode};
use crate::team::{Member, NewMember};
use crate::team_keys::{Identity, canonical, fingerprint, verify};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub colour: u32,
    pub utc_offset: i32,
    /// Their public key, in Base64.
    pub key: String,
    /// Who let them in: their own id for the team's maker.
    pub added_by: String,
    /// The invite's one-time token and the inviter's signature of it (the ticket); empty for the maker.
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub ticket: String,
    /// Their own signature of everything above.
    pub signature: String,
}

/// Why an entry wasn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The id isn't their key's fingerprint, or the key isn't one.
    WrongId,
    BadSignature,
    /// Whoever it says let them in isn't in the team, or didn't sign the ticket.
    BadTicket,
    /// Someone has already come in with that invite.
    TokenUsed,
    /// Only the team's maker signs their own entry.
    SelfAdded,
    /// The id is already in the team with another key.
    Taken,
}

impl Entry {
    fn signed_bytes(&self, team: &str) -> Vec<u8> {
        let colour = self.colour.to_string();
        let offset = self.utc_offset.to_string();
        canonical(&["limoniter-team roster 1", team, &self.id, &self.name, &colour, &offset, &self.key, &self.added_by, &self.token, &self.ticket])
    }

    /// An entry for me, signed by me. `invite` is (inviter, token, ticket) when joining; None for the team's maker.
    pub fn signed(team: &str, identity: &Identity, me: &NewMember, invite: Option<(&str, &str, &str)>) -> Entry {
        let id = identity.id();
        let (added_by, token, ticket) = invite.map_or((id.clone(), "", ""), |(by, token, ticket)| (by.to_string(), token, ticket));
        let mut entry = Entry {
            id,
            name: me.name.clone(),
            colour: me.colour,
            utc_offset: me.utc_offset,
            key: base64_encode(identity.public_key(), false),
            added_by,
            token: token.to_string(),
            ticket: ticket.to_string(),
            signature: String::new(),
        };
        entry.signature = base64_encode(&identity.sign(&entry.signed_bytes(team)), false);
        entry
    }

    pub fn public_key(&self) -> Vec<u8> {
        base64_decode(&self.key).unwrap_or_default()
    }

    pub fn member(&self) -> Member {
        Member { id: self.id.clone(), name: self.name.clone(), colour: self.colour, utc_offset: self.utc_offset }
    }

    /// Its own signature and id, which don't depend on anyone else.
    fn self_consistent(&self, team: &str) -> Result<(), Refused> {
        let key = self.public_key();
        if key.len() != 32 || fingerprint(&key) != self.id {
            return Err(Refused::WrongId);
        }
        let signature = base64_decode(&self.signature).map_err(|_| Refused::BadSignature)?;
        if !verify(&key, &self.signed_bytes(team), &signature) {
            return Err(Refused::BadSignature);
        }
        Ok(())
    }
}

/// What an inviter signs so the others can tell the invite is real.
fn ticket_bytes(team: &str, inviter: &str, token: &str) -> Vec<u8> {
    canonical(&["limoniter-team invite 1", team, inviter, token])
}

/// A ticket for an invite: the inviter's signature of its token.
pub fn ticket(team: &str, inviter: &Identity, token: &str) -> String {
    base64_encode(&inviter.sign(&ticket_bytes(team, &inviter.id(), token)), false)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    pub team: String,
    entries: BTreeMap<String, Entry>,
}

impl Roster {
    /// A new team's roster, with its maker alone.
    pub fn founded(team: &str, maker: Entry) -> Roster {
        let mut entries = BTreeMap::new();
        entries.insert(maker.id.clone(), maker);
        Roster { team: team.to_string(), entries }
    }

    /// A roster as an invite or a saved file has it, checked entry by entry back to the team's maker. Entries that
    /// don't check out are left out.
    pub fn checked(team: &str, list: Vec<Entry>) -> Roster {
        let mut roster = Roster { team: team.to_string(), entries: BTreeMap::new() };
        let (makers, mut rest): (Vec<Entry>, Vec<Entry>) = list.into_iter().partition(|e| e.added_by == e.id);
        // There's one maker; if a list somehow has more, none is trusted over the others.
        if let [maker] = makers.as_slice()
            && maker.self_consistent(team).is_ok()
        {
            roster.entries.insert(maker.id.clone(), maker.clone());
        }
        // Each pass takes those whose inviter is already in, so the order of the list doesn't matter.
        loop {
            let before = rest.len();
            rest.retain(|entry| roster.admit(entry.clone()).is_err());
            if rest.len() == before {
                break;
            }
        }
        roster
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    pub fn list(&self) -> Vec<Entry> {
        self.entries.values().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.get(id)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn key_of(&self, id: &str) -> Option<Vec<u8>> {
        self.entries.get(id).map(Entry::public_key)
    }

    /// Who came in with an invite's token, if anyone has.
    pub fn used_by(&self, token: &str) -> Option<&Entry> {
        if token.is_empty() {
            return None;
        }
        self.entries.values().find(|e| e.token == token)
    }

    /// Whether this ticket is the named member's signature of this token.
    pub fn ticket_is_good(&self, inviter: &str, token: &str, ticket: &str) -> bool {
        let Some(key) = self.key_of(inviter) else { return false };
        let Ok(signature) = base64_decode(ticket) else { return false };
        !token.is_empty() && verify(&key, &ticket_bytes(&self.team, inviter, token), &signature)
    }

    /// Takes in someone who joined with an invite, once their entry checks out. Already in with the same key is fine.
    pub fn admit(&mut self, entry: Entry) -> Result<(), Refused> {
        entry.self_consistent(&self.team)?;
        if let Some(there) = self.entries.get(&entry.id) {
            return if there.key == entry.key { Ok(()) } else { Err(Refused::Taken) };
        }
        if entry.added_by == entry.id {
            return Err(Refused::SelfAdded);
        }
        if !self.ticket_is_good(&entry.added_by, &entry.token, &entry.ticket) {
            return Err(Refused::BadTicket);
        }
        if self.used_by(&entry.token).is_some() {
            return Err(Refused::TokenUsed);
        }
        self.entries.insert(entry.id.clone(), entry);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> NewMember {
        NewMember { name: name.into(), colour: 0x336699, utc_offset: 120 }
    }

    #[test]
    fn a_roster_checks_back_to_its_maker_and_each_invite_lets_one_in() {
        let team = "00112233aabbccdd";
        let maker = Identity::generate().unwrap();
        let mut roster = Roster::founded(team, Entry::signed(team, &maker, &person("Jolyon"), None));
        let token = "tok-1";
        let ticket = ticket(team, &maker, token);
        let pavel = Identity::generate().unwrap();
        let entry = Entry::signed(team, &pavel, &person("Pavel"), Some((&maker.id(), token, &ticket)));
        assert_eq!(roster.admit(entry.clone()), Ok(()));
        assert_eq!(roster.admit(entry.clone()), Ok(()), "the same person again changes nothing");
        assert_eq!(roster.len(), 2);

        let sneak = Identity::generate().unwrap();
        assert_eq!(roster.admit(Entry::signed(team, &sneak, &person("Sneak"), Some((&maker.id(), token, &ticket)))), Err(Refused::TokenUsed));
        assert_eq!(roster.admit(Entry::signed(team, &sneak, &person("Sneak"), Some((&maker.id(), "tok-2", &ticket)))), Err(Refused::BadTicket));
        assert_eq!(roster.admit(Entry::signed(team, &sneak, &person("Sneak"), None)), Err(Refused::SelfAdded));
        let mut renamed = Entry::signed(team, &sneak, &person("Sneak"), Some((&maker.id(), "tok-3", &crate::team_roster::ticket(team, &maker, "tok-3"))));
        renamed.name = "Jolyon".into();
        assert_eq!(roster.admit(renamed), Err(Refused::BadSignature), "a changed entry no longer matches its signature");

        // Read back in any order, the roster comes out the same; a forged maker is left out.
        let mut list = roster.list();
        list.reverse();
        assert_eq!(Roster::checked(team, list.clone()), roster);
        list.push(Entry::signed(team, &sneak, &person("Another maker"), None));
        assert_eq!(Roster::checked(team, list).len(), 0, "two makers: nobody is trusted");
    }
}

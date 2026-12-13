//! "Find it in the demoscene archive": from a checksum list's entry for a demo, a music disk or a diskmag (or a ZXDB
//! entry that is one) to the productions in the demoscene archive (`scene.rs`) that may be the same.
//!
//! A match is never claimed. The candidates are listed with what agrees (title, group, year), and the person opens one
//! to see for themselves; even when all three agree it is only "title, group and year agree".

use std::sync::Arc;

use crate::catalogue::{self, Entry, Hit, Job, Query, Source};
use crate::i18n::{tf, tr};

/// What a checksum list's name says about a production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub title: String,
    /// The groups named in the publisher's place ("Pixel Crew - Byte Brigade" is two).
    pub groups: Vec<String>,
    pub year: Option<i32>,
    /// The machines the entry is for, as Limoniter's ids; empty when unknown.
    pub machines: Vec<&'static str>,
}

/// Whether a checksum list is one of demos or music: TOSEC's are named "Commodore Amiga - Demos - Packs".
fn list_is_scene(list: &str) -> bool {
    let list = list.to_lowercase();
    list.split(" - ").skip(1).any(|part| part.starts_with("demo") || part.starts_with("music") || part.starts_with("diskmag") || part.starts_with("intro"))
}

/// What to look for from an entry, when it is one worth looking for: a checksum list's from a Demos or Music list, or a
/// ZXDB entry whose genre says demo or music.
pub fn wanted(entry: &Entry) -> Option<Wanted> {
    let worth = match entry.source {
        crate::catalogue_dat::SOURCE_ID => entry.machine.as_deref().is_some_and(list_is_scene),
        crate::zxdb::SOURCE_ID => entry.genre.as_deref().is_some_and(|g| {
            let g = g.to_lowercase();
            g.contains("demo") || g.contains("music")
        }),
        _ => false,
    };
    if !worth || entry.title.trim().is_empty() {
        return None;
    }
    let mut groups = Vec::new();
    for release in &entry.releases {
        for publisher in &release.publishers {
            groups.extend(split_groups(&publisher.name));
        }
    }
    Some(Wanted { title: entry.title.trim().to_string(), groups, year: entry.year, machines: entry.machines.clone() })
}

/// The groups in a publisher's place: "Pixel Crew - Byte Brigade", "Fairlight & Trilogy", "TRSI / Tristar".
pub fn split_groups(text: &str) -> Vec<String> {
    let text = text.replace(" & ", " - ").replace(" / ", " - ").replace(" + ", " - ");
    text.split(" - ").map(|g| g.trim().to_string()).filter(|g| !g.is_empty() && g != "-").collect()
}

/// A production that may be the one, and what agrees.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub hit: Hit,
    pub title: bool,
    pub group: bool,
    pub year: bool,
}

impl Candidate {
    /// How many of title, group and year agree.
    pub fn agreeing(&self) -> u8 {
        self.title as u8 + self.group as u8 + self.year as u8
    }

    /// What agrees, in words, for the list.
    pub fn words(&self) -> String {
        let mut agree: Vec<&str> = Vec::new();
        if self.title {
            agree.push(tr("title"));
        }
        if self.group {
            agree.push(tr("group"));
        }
        if self.year {
            agree.push(tr("year"));
        }
        if agree.is_empty() {
            tr("only the name is alike").to_string()
        } else {
            tf!("{} agree", agree.join(", "))
        }
    }
}

/// What to ask the archive: the title as a person would search for it. A trailing "(demo)" and the like are not in
/// Pouët's titles.
pub fn search_words(wanted: &Wanted) -> String {
    wanted.title.clone()
}

/// The candidates among hits, the likeliest first. A hit on another machine than the entry's is left out.
pub fn candidates(wanted: &Wanted, hits: Vec<Hit>) -> Vec<Candidate> {
    let title = crate::scene::plain(&wanted.title);
    let groups: Vec<String> = wanted.groups.iter().map(|g| crate::scene::plain(g)).filter(|g| !g.is_empty()).collect();
    let mut found: Vec<Candidate> = hits
        .into_iter()
        .filter(|h| wanted.machines.is_empty() || h.machines.is_empty() || h.machines.iter().any(|m| wanted.machines.contains(m)))
        .map(|hit| {
            let same_title = crate::scene::plain(&hit.title) == title;
            let made_by: Vec<String> = split_groups(hit.publisher.as_deref().unwrap_or_default()).iter().flat_map(|g| g.split(", ").map(str::to_string).collect::<Vec<_>>()).map(|g| crate::scene::plain(&g)).collect();
            let same_group = groups.iter().any(|g| made_by.contains(g));
            let same_year = wanted.year.is_some() && hit.year == wanted.year;
            Candidate { hit, title: same_title, group: same_group, year: same_year }
        })
        .collect();
    // A year alone says nothing: a hit is worth a person's look when its title or its group agrees.
    found.retain(|c| c.title || c.group);
    found.sort_by(|a, b| b.agreeing().cmp(&a.agreeing()).then_with(|| b.title.cmp(&a.title)).then_with(|| b.hit.score.cmp(&a.hit.score)).then_with(|| a.hit.title.cmp(&b.hit.title)));
    found.truncate(12);
    found
}

/// The search for one entry's candidates: idle, under way, or done.
#[derive(Default)]
pub enum Finder {
    #[default]
    Idle,
    Running(Job<Vec<Candidate>>),
    Done(Vec<Candidate>),
    Failed(String),
}

impl Finder {
    /// Starts looking (once the person has asked). Does nothing while it is looking.
    pub fn start(&mut self, sources: &[Arc<dyn Source>], wanted: Wanted) {
        if matches!(self, Finder::Running(_)) {
            return;
        }
        let Some(source) = catalogue::source(sources, crate::scene::SOURCE_ID).cloned() else {
            *self = Finder::Failed(tr("The demoscene archive isn't here.").to_string());
            return;
        };
        *self = Finder::Running(Job::start("scene-find", move |_| {
            let query = Query { text: search_words(&wanted), most: 100, ..Query::default() };
            let mut hits = source.search(&query)?;
            // A title with a number or an edition on the end may be listed without it: try the group's name alone too
            // when the title found nothing.
            if hits.is_empty()
                && let Some(group) = wanted.groups.first()
            {
                hits = source.search(&Query { text: group.clone(), most: 100, ..Query::default() })?;
            }
            Ok(candidates(&wanted, hits))
        }));
    }

    /// Hears from the search.
    pub fn tick(&mut self) {
        if let Finder::Running(job) = self
            && let Some(result) = job.result()
        {
            *self = match result {
                Ok(found) => Finder::Done(found),
                Err(why) => Finder::Failed(why),
            };
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Finder::Running(_))
    }
}

#[cfg(test)]
#[path = "scene_find_tests.rs"]
mod tests;

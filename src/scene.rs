//! The demoscene archive as a catalogue: demos, intros, music disks and diskmags, which were made to be spread.
//!
//! Two public services share the work, and each is asked only for what it is good at:
//!
//! - **Pouët** (pouet.net) says what a production is: its title, groups, party, year, machine and screenshot. Its API
//!   (`api.pouet.net`) is public and answers without credentials.
//! - **scene.org** (files.scene.org) holds the files. Its API says whether a file is there and how big it is, and its
//!   `get` address leads to a mirror. scene.org says it has the distribution rights of what it holds.
//!
//! Everything is on the person's request: nothing is fetched until a search is made, a page is opened or a file's
//! Open or Run is clicked, one request at a time with a pause between, under a User-Agent naming Limoniter. What comes
//! back is kept in `catalogue/scene/` in the data folder, so asking again costs nothing. If either site asks us to
//! stop, take this module out.
//!
//! Only machines Limoniter knows are shown (a production for Windows alone is left out), and only scene.org's files are
//! fetched; a link to anywhere else is shown but never followed.

#[cfg(test)]
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::catalogue::{Availability, Credit, Download, Entry, FileKind, Hit, Label, LabelRef, Note, Progress, Query, Release, Stage, Status, Why};

pub const SOURCE_ID: &str = "scene";

const POUET_API: &str = "https://api.pouet.net/v1";
const SCENE_API: &str = "https://files.scene.org/api";
const GET_PREFIX: &str = "https://files.scene.org/get/";
const VIEW_PREFIX: &str = "https://files.scene.org/view/";
const SCREENSHOTS: &str = "https://content.pouet.net/";

/// The most a production's file may be.
const MOST_FILE: u64 = 64 << 20;
/// The most all of what an archive unpacks to may be, and how many files.
const MOST_UNPACKED: u64 = 128 << 20;
const MOST_FILES: usize = 500;
const MOST_PAGE: u64 = 8 << 20;
/// How long a search's answer is kept, and a production's.
const SEARCH_KEPT: u64 = 24 * 3600;
const PROD_KEPT: u64 = 14 * 24 * 3600;
/// The pause between two requests to the web.
const PAUSE: Duration = Duration::from_millis(1000);

// ---------- The web ----------

/// Where answers come from: the web, or in the tests a folder of recorded answers.
pub trait Web: Send + Sync {
    fn get(&self, address: &str, most: u64, progress: &Progress) -> Result<Vec<u8>, String>;
}

/// The real web: one request at a time (the lock is held through the whole request), a pause after each.
struct Live {
    last: Mutex<Option<Instant>>,
}

impl Web for Live {
    fn get(&self, address: &str, most: u64, progress: &Progress) -> Result<Vec<u8>, String> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = *last {
            let waited = at.elapsed();
            if waited < PAUSE {
                std::thread::sleep(PAUSE - waited);
            }
        }
        let result = (|| {
            let (reader, size) = crate::zxdb_import::open(address)?;
            if size.is_some_and(|s| s > most) {
                return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
            }
            progress.begin(Stage::Fetching, size.unwrap_or(0));
            crate::zxdb_import::read_limited(reader, most, progress)
        })();
        *last = Some(Instant::now());
        result
    }
}

/// Percent-escapes the text of a query.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn search_url(text: &str) -> String {
    format!("{POUET_API}/search/prod/?q={}", encode(text))
}

pub fn prod_url(id: i64) -> String {
    format!("{POUET_API}/prod/?id={id}")
}

pub fn group_url(id: i64) -> String {
    format!("{POUET_API}/group/?id={id}")
}

/// scene.org's question about a file: is it there, and how big.
pub fn resolve_url(view: &str) -> String {
    format!("{SCENE_API}/resolve/?url={}&full=1", encode(view))
}

/// Where Limoniter keeps what it has fetched from the archive: `catalogue/scene` in the data folder.
pub fn folder() -> Option<PathBuf> {
    crate::settings::data_folder().map(|f| f.join("catalogue").join("scene"))
}

// ---------- What Pouët says ----------

/// The machines Limoniter knows, by Pouët's names for them.
const PLATFORMS: &[(&str, &str)] = &[
    ("Amiga OCS/ECS", "amiga"),
    ("Amiga AGA", "amiga"),
    ("Amiga PPC/RTG", "amiga"),
    ("Commodore 64", "c64"),
    ("C64 DTV", "c64"),
    ("Commodore 128", "c128"),
    ("VIC 20", "vic20"),
    ("C16/116/plus4", "plus4"),
    ("Commodore PET", "pet"),
    ("Atari ST", "atarist"),
    ("Atari STe", "atarist"),
    ("Atari Falcon 030", "atarist"),
    ("Atari TT 030", "atarist"),
    ("Atari XL/XE", "atari8"),
    ("Atari VCS", "atari2600"),
    ("Atari 7800", "atari7800"),
    ("ZX Spectrum", "spectrum48"),
    ("ZX Enhanced", "spectrum48"),
    ("ZX-81", "zx81"),
    ("Amstrad CPC", "cpc"),
    ("Amstrad Plus", "cpc"),
    ("MSX", "msx"),
    ("MSX 2", "msx"),
    ("MSX 2 plus", "msx"),
    ("MSX Turbo-R", "msx"),
    ("BBC Micro", "bbc"),
    ("MS-Dos", "pc"),
    ("MS-Dos/gus", "pc"),
    ("Sinclair QL", "ql"),
    ("Apple II", "apple2"),
    ("Apple II GS", "apple2"),
    ("SEGA Genesis/Mega Drive", "megadrive"),
    ("SEGA Master System", "mastersystem"),
    ("SEGA Game Gear", "gamegear"),
    ("NES/Famicom", "nes"),
    ("SNES/Super Famicom", "snes"),
    ("Gameboy", "gameboy"),
    ("TRS-80/CoCo/Dragon", "coco"),
    ("Vectrex", "vectrex"),
];

/// The machines the archive covers, as Limoniter's ids.
pub const MACHINES: &[&str] = &["amiga", "c64", "c128", "vic20", "plus4", "pet", "atarist", "atari8", "atari2600", "atari7800", "spectrum48", "zx81", "cpc", "msx", "bbc", "pc", "ql", "apple2", "megadrive", "mastersystem", "gamegear", "nes", "snes", "gameboy", "coco", "vectrex"];

/// One production as Pouët describes it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Prod {
    pub id: i64,
    pub name: String,
    /// "demo", "musicdisk", "diskmag", "intro"...
    pub kind: String,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
    pub groups: Vec<(i64, String, Option<String>)>,
    /// Pouët's names for its machines.
    pub platforms: Vec<String>,
    /// The machines Limoniter knows among them.
    pub machines: Vec<&'static str>,
    pub party: Option<String>,
    pub party_year: Option<i32>,
    pub place: Option<u32>,
    pub compo: Option<String>,
    /// Its main file as Pouët gives it, then the other links.
    pub links: Vec<String>,
    pub screenshot: Option<String>,
    pub votes: i64,
}

fn text(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn number(v: &Value, key: &str) -> Option<i64> {
    text(v, key)?.parse().ok()
}

/// Reads one production from Pouët's JSON (a search's result or a prod's page; the page has more).
pub fn parse_prod(v: &Value) -> Option<Prod> {
    let id = number(v, "id")?;
    let name = text(v, "name")?;
    let mut prod = Prod { id, name, kind: text(v, "type").unwrap_or_default(), ..Prod::default() };
    if let Some(date) = text(v, "releaseDate") {
        let mut parts = date.split('-').map(|p| p.parse::<u32>().ok().filter(|n| *n > 0));
        prod.year = parts.next().flatten().map(|y| y as i32);
        prod.month = parts.next().flatten().filter(|m| *m <= 12);
        prod.day = parts.next().flatten().filter(|d| *d <= 31);
    }
    if let Some(groups) = v.get("groups").and_then(Value::as_array) {
        for g in groups {
            if let (Some(gid), Some(gname)) = (number(g, "id"), text(g, "name")) {
                prod.groups.push((gid, gname, text(g, "acronym")));
            }
        }
    }
    if let Some(platforms) = v.get("platforms").and_then(Value::as_object) {
        for p in platforms.values() {
            if let Some(name) = text(p, "name") {
                if let Some((_, machine)) = PLATFORMS.iter().find(|(n, _)| *n == name)
                    && !prod.machines.contains(machine)
                {
                    prod.machines.push(machine);
                }
                prod.platforms.push(name);
            }
        }
    }
    prod.party = v.get("party").and_then(|p| text(p, "name"));
    prod.party_year = number(v, "party_year").filter(|y| *y > 0).map(|y| y as i32);
    prod.place = number(v, "party_place").filter(|p| *p > 0).map(|p| p as u32);
    prod.compo = text(v, "party_compo_name");
    if let Some(main) = text(v, "download") {
        prod.links.push(main);
    }
    if let Some(more) = v.get("downloadLinks").and_then(Value::as_array) {
        for link in more {
            if let Some(address) = text(link, "link").filter(|a| !prod.links.contains(a)) {
                prod.links.push(address);
            }
        }
    }
    prod.screenshot = text(v, "screenshot");
    prod.votes = number(v, "voteup").unwrap_or(0);
    Some(prod)
}

/// A search's answer: the productions it lists, in Pouët's order.
pub fn parse_search(bytes: &[u8]) -> Result<Vec<Prod>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| crate::i18n::tf!("Pouët's answer couldn't be read: {e}"))?;
    // Pouët answers `{"error": true}` when nothing matches: that's nothing found, not a failure (0.23's first
    // preview said "Pouët couldn't search for that" to every search that found nothing).
    let found = v.get("results").and_then(Value::as_object).map(|r| r.values().filter_map(parse_prod).collect()).unwrap_or_default();
    Ok(found)
}

/// One production's page; None when Pouët has no such production.
pub fn parse_one(bytes: &[u8]) -> Result<Option<Prod>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| crate::i18n::tf!("Pouët's answer couldn't be read: {e}"))?;
    Ok(v.get("prod").and_then(parse_prod))
}

/// A group's page: its name and its productions.
pub fn parse_group(bytes: &[u8]) -> Result<Option<(String, Vec<Prod>)>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| crate::i18n::tf!("Pouët's answer couldn't be read: {e}"))?;
    let Some(group) = v.get("group") else { return Ok(None) };
    let name = text(group, "name").unwrap_or_default();
    let prods = group.get("prods").and_then(Value::as_array).map(|p| p.iter().filter_map(parse_prod).collect()).unwrap_or_default();
    Ok(Some((name, prods)))
}

/// The kind of production in words.
pub fn kind_words(kind: &str) -> String {
    use crate::i18n::tr;
    match kind {
        "demo" => tr("Demo"),
        "intro" => tr("Intro"),
        "64intro" => tr("64 byte intro"),
        "256b" => tr("256 byte intro"),
        "4k" => tr("4K intro"),
        "40k" => tr("40K intro"),
        "musicdisk" => tr("Music disk"),
        "diskmag" => tr("Diskmag"),
        "cracktro" => tr("Cracktro"),
        "slideshow" => tr("Slideshow"),
        "game" => tr("Game"),
        "tool" => tr("Tool"),
        "invitation" => tr("Invitation"),
        "report" => tr("Party report"),
        "bbstro" => tr("BBS intro"),
        "demopack" => tr("Demo pack"),
        "artpack" => tr("Art pack"),
        "votedisk" => tr("Vote disk"),
        "mag" => tr("Magazine"),
        "" => "",
        other => return other.to_string(),
    }
    .to_string()
}

/// The ordinal of a place in a compo: "3rd".
fn place_words(place: u32) -> String {
    crate::i18n::tf!("place {place}")
}

/// Lower-case letters and digits only, for comparing titles and names.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether every word (each `plain`) is in the production's title, a group's name or a group's acronym.
fn has_every_word(prod: &Prod, words: &[String]) -> bool {
    let mut places = vec![plain(&prod.name)];
    for g in &prod.groups {
        places.push(plain(&g.1));
        if let Some(a) = &g.2 {
            places.push(plain(a));
        }
    }
    words.iter().all(|w| places.iter().any(|p| p.contains(w.as_str())))
}

fn groups_words(prod: &Prod) -> Option<String> {
    (!prod.groups.is_empty()).then(|| prod.groups.iter().map(|g| g.1.clone()).collect::<Vec<_>>().join(", "))
}

fn hit_of(prod: &Prod, why: Why, score: i64) -> Hit {
    let on_scene = prod.links.iter().any(|l| scene_path(l).is_some());
    Hit {
        source: SOURCE_ID,
        id: prod.id,
        title: prod.name.clone(),
        year: prod.year,
        publisher: groups_words(prod),
        machine: (!prod.platforms.is_empty()).then(|| prod.platforms.join(", ")),
        machines: prod.machines.clone(),
        genre: (!prod.kind.is_empty()).then(|| kind_words(&prod.kind)),
        availability: availability(on_scene),
        screen: None,
        why,
        score,
    }
}

fn availability(on_scene: bool) -> Availability {
    if on_scene {
        Availability { status: Status::Available, text: crate::i18n::tr("Its file is in the scene.org archive").to_string() }
    } else {
        Availability { status: Status::Elsewhere, text: crate::i18n::tr("Not in the scene.org archive: Pouët links to it elsewhere").to_string() }
    }
}

/// The path inside scene.org that an address names (`/demos/groups/x/y.zip`), when it's one of scene.org's file pages.
pub fn scene_path(address: &str) -> Option<String> {
    let rest = [VIEW_PREFIX, GET_PREFIX, "http://files.scene.org/view/", "http://files.scene.org/get/"].iter().find_map(|p| address.strip_prefix(p))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    (!rest.is_empty() && !rest.ends_with('/')).then(|| rest.to_string())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && at + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&text[at + 1..at + 3], 16)
        {
            out.push(byte);
            at += 3;
            continue;
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The entry's page: everything Pouët says, with its files as downloads.
pub fn entry_of(prod: &Prod) -> Entry {
    let on_scene = prod.links.iter().any(|l| scene_path(l).is_some());
    let mut downloads = Vec::new();
    for (n, link) in prod.links.iter().enumerate() {
        let id = n as i64 + 1;
        match scene_path(link) {
            Some(path) => {
                let name = safe_file_name(&percent_decode(path.rsplit('/').next().unwrap_or(&path)));
                let packed = matches!(ending(&name).as_str(), "zip" | "lha" | "lzh");
                // A production's disk image or its archive is run on the machine it's for.
                let kind = if prod.machines.is_empty() { FileKind::Archive } else if packed || crate::catalogue_dat::kind_of_name(&name) == FileKind::Disk { FileKind::Disk } else { crate::catalogue_dat::kind_of_name(&name) };
                downloads.push(Download {
                    id,
                    entry: prod.id,
                    kind,
                    kind_text: if packed { crate::i18n::tr("Archive from scene.org").to_string() } else { crate::i18n::tr("File from scene.org").to_string() },
                    machine: prod.platforms.first().cloned(),
                    size: None,
                    md5: None,
                    link: link.clone(),
                    url: Some(format!("{GET_PREFIX}{path}")),
                    name,
                    fetchable: true,
                    refused: None,
                    release: 0,
                    year: prod.year,
                    demo: true,
                    border: None,
                    comments: None,
                });
            }
            None => downloads.push(Download {
                id,
                entry: prod.id,
                kind: FileKind::Link,
                kind_text: crate::i18n::tr("Link elsewhere").to_string(),
                machine: None,
                size: None,
                md5: None,
                link: link.clone(),
                url: Some(link.clone()),
                name: link.clone(),
                fetchable: false,
                refused: Some(crate::i18n::tr("It isn't in the scene.org archive, so Limoniter doesn't fetch it: open the link in your browser.").to_string()),
                release: 0,
                year: prod.year,
                demo: true,
                border: None,
                comments: None,
            }),
        }
    }
    if let Some(shot) = prod.screenshot.as_ref().filter(|s| s.starts_with(SCREENSHOTS)) {
        let name = safe_file_name(shot.rsplit('/').next().unwrap_or("screenshot.png"));
        downloads.push(Download {
            id: 1000,
            entry: prod.id,
            kind: FileKind::RunningScreen,
            kind_text: crate::i18n::tr("Screenshot").to_string(),
            machine: None,
            size: None,
            md5: None,
            link: shot.clone(),
            url: Some(shot.clone()),
            name,
            fetchable: true,
            refused: None,
            release: 0,
            year: prod.year,
            demo: false,
            border: None,
            comments: None,
        });
    }
    let publishers: Vec<LabelRef> = prod.groups.iter().map(|g| LabelRef { id: g.0, name: g.1.clone() }).collect();
    let mut notes = Vec::new();
    if let Some(party) = &prod.party {
        let mut line = party.clone();
        if let Some(year) = prod.party_year {
            line = crate::i18n::tf!("{line} {year}");
        }
        let mut more: Vec<String> = Vec::new();
        more.extend(prod.compo.clone());
        more.extend(prod.place.map(place_words));
        if !more.is_empty() {
            line = format!("{line}: {}", more.join(", "));
        }
        notes.push(Note { kind: crate::i18n::tr("Party").to_string(), text: line });
    }
    notes.push(Note { kind: crate::i18n::tr("Pouët").to_string(), text: format!("https://www.pouet.net/prod.php?which={}", prod.id) });
    Entry {
        source: SOURCE_ID,
        id: prod.id,
        title: prod.name.clone(),
        machine: (!prod.platforms.is_empty()).then(|| prod.platforms.join(", ")),
        machines: prod.machines.clone(),
        year: prod.year,
        genre: (!prod.kind.is_empty()).then(|| kind_words(&prod.kind)),
        players: None,
        language: None,
        availability: availability(on_scene),
        authors: prod.groups.iter().map(|g| Credit { label: LabelRef { id: g.0, name: g.1.clone() }, team: None, roles: vec![crate::i18n::tr("Group").to_string()] }).collect(),
        releases: vec![Release { number: 0, year: prod.year, month: prod.month, day: prod.day, publishers, price: None }],
        aliases: Vec::new(),
        downloads,
        references: Vec::new(),
        relations: Vec::new(),
        remakes: Vec::new(),
        notes,
    }
}

fn ending(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

fn safe_file_name(name: &str) -> String {
    crate::zxdb::safe_name(name)
}

// ---------- Unpacking ----------

/// The files of an archive, each with its folders (made safe), unpacked. None of the archive's own names reaches the
/// disk as it is. Too many files, or too much, is refused.
pub fn unpack(bytes: Vec<u8>, name: &str) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    let volume = crate::media::open(Arc::new(bytes), name)?;
    let mut files = Vec::new();
    let mut total = 0u64;
    walk(&*volume, None, PathBuf::new(), 0, &mut files, &mut total)?;
    if files.is_empty() {
        return Err(crate::i18n::tf!("There's nothing in {name}."));
    }
    Ok(files)
}

fn walk(volume: &dyn crate::media::Volume, dir: Option<&crate::media::Entry>, base: PathBuf, depth: usize, files: &mut Vec<(PathBuf, Vec<u8>)>, total: &mut u64) -> Result<(), String> {
    if depth > 6 {
        return Ok(());
    }
    for entry in volume.list(dir)? {
        let part = safe_file_name(&entry.name);
        if entry.is_dir {
            walk(volume, Some(&entry), base.join(part), depth + 1, files, total)?;
            continue;
        }
        if files.len() >= MOST_FILES {
            return Err(crate::i18n::tr("That archive holds more files than Limoniter will unpack.").to_string());
        }
        *total += entry.size;
        if entry.size > MOST_FILE || *total > MOST_UNPACKED {
            return Err(crate::i18n::tr("That archive unpacks to more than Limoniter will keep.").to_string());
        }
        let bytes = volume.read(&entry)?;
        files.push((base.join(part), bytes));
    }
    Ok(())
}

/// The file to open first among those unpacked: a disk image, else a tape or snapshot, else a program, else anything
/// but plain text.
pub fn main_file(files: &[PathBuf]) -> Option<&PathBuf> {
    let rank = |p: &PathBuf| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        match ending(name).as_str() {
            "adf" | "adz" | "dms" | "d64" | "d71" | "d81" | "g64" | "st" | "msa" | "dsk" | "atr" | "xfd" | "trd" | "ipf" => 0,
            "t64" | "tap" | "tzx" | "z80" | "sna" | "cas" | "cdt" => 1,
            "prg" | "tos" | "exe" | "com" | "bin" | "rom" | "sid" | "mod" | "med" | "xm" | "ym" | "sap" => 2,
            "txt" | "nfo" | "diz" | "doc" | "md" | "gif" | "png" | "jpg" | "info" | "readme" => 9,
            _ => 3,
        }
    };
    files.iter().min_by_key(|p| (rank(p), p.components().count(), (*p).clone()))
}

// ---------- The source ----------

pub struct Scene {
    folder: PathBuf,
    web: Arc<dyn Web>,
}

impl Scene {
    pub fn new(folder: PathBuf) -> Scene {
        Scene { folder, web: Arc::new(Live { last: Mutex::new(None) }) }
    }

    /// With answers from somewhere else (the tests).
    #[cfg(test)]
    pub fn with_web(folder: PathBuf, web: Arc<dyn Web>) -> Scene {
        Scene { folder, web }
    }

    /// An answer from Pouët or scene.org's API, kept for `keep` seconds. When the web can't be reached an older answer
    /// is better than none.
    fn answer(&self, address: &str, keep: u64) -> Result<Vec<u8>, String> {
        let name = format!("{}.json", crate::dev_hash::hex(&crate::dev_hash::md5(address.as_bytes())));
        let place = self.folder.join("api").join(name);
        let age = std::fs::metadata(&place).ok().and_then(|m| m.modified().ok()).and_then(|t| SystemTime::now().duration_since(t).ok());
        if let (Some(age), Ok(bytes)) = (age, std::fs::read(&place))
            && age.as_secs() < keep
        {
            return Ok(bytes);
        }
        match self.web.get(address, MOST_PAGE, &Progress::default()) {
            Ok(bytes) => {
                if serde_json::from_slice::<Value>(&bytes).is_ok() {
                    let _ = std::fs::create_dir_all(place.parent().unwrap_or(&self.folder));
                    let _ = std::fs::write(&place, &bytes);
                }
                Ok(bytes)
            }
            Err(e) => std::fs::read(&place).map_err(|_| e),
        }
    }

    /// The productions that match some words (any of Limoniter's machines), best first.
    pub fn find(&self, query: &Query) -> Result<Vec<Hit>, String> {
        let wanted = plain(&query.text);
        if wanted.chars().count() < 2 || query.type_ins_only {
            return Ok(Vec::new());
        }
        let mut prods = parse_search(&self.answer(&search_url(query.text.trim()), SEARCH_KEPT)?)?;
        // Pouët matches the words as one phrase, in titles only. With nothing found, the two longest words are asked
        // for alone, and what has every word in its title, its groups' names or their acronyms is kept.
        let words: Vec<String> = query.text.split_whitespace().map(plain).filter(|w| !w.is_empty()).collect();
        if prods.is_empty() && words.len() > 1 {
            let mut longest: Vec<&String> = words.iter().filter(|w| w.chars().count() >= 3).collect();
            longest.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
            for word in longest.into_iter().take(2) {
                for prod in parse_search(&self.answer(&search_url(word), SEARCH_KEPT)?)? {
                    if !prods.iter().any(|p| p.id == prod.id) {
                        prods.push(prod);
                    }
                }
            }
            prods.retain(|p| has_every_word(p, &words));
        }
        // A group the words name (by its name or its acronym, "BBR" say): its other productions too, from its page.
        let whole = plain(&query.text);
        let named = prods.iter().flat_map(|p| p.groups.iter()).find(|g| plain(&g.1) == whole || g.2.as_deref().is_some_and(|a| plain(a) == whole)).map(|g| (g.0, g.1.clone(), g.2.clone()));
        if let Some((id, name, acronym)) = named
            && let Some((_, mut theirs)) = parse_group(&self.answer(&group_url(id), PROD_KEPT)?)?
        {
            for prod in &mut theirs {
                if prod.groups.is_empty() {
                    prod.groups.push((id, name.clone(), acronym.clone()));
                }
            }
            for prod in theirs {
                if !prods.iter().any(|p| p.id == prod.id) {
                    prods.push(prod);
                }
            }
        }
        let mut hits = Vec::new();
        for prod in prods.iter().filter(|p| !p.machines.is_empty()) {
            if query.machine.as_deref().is_some_and(|m| !prod.machines.contains(&m)) {
                continue;
            }
            if let (Some((from, to)), Some(year)) = (query.years, prod.year)
                && !(from..=to).contains(&year)
            {
                continue;
            }
            if query.years.is_some() && prod.year.is_none() {
                continue;
            }
            if let Some(genre) = &query.genre
                && !kind_words(&prod.kind).starts_with(genre.as_str())
            {
                continue;
            }
            let title = plain(&prod.name);
            let (why, score) = if title == wanted {
                (Why::Title, 1000)
            } else if title.starts_with(&wanted) {
                (Why::Title, 700)
            } else if title.contains(&wanted) {
                (Why::Title, 400)
            } else if let Some(group) = prod.groups.iter().find(|g| plain(&g.1).contains(&wanted)) {
                (Why::Author(group.1.clone()), 200)
            } else {
                (Why::Title, 100)
            };
            hits.push(hit_of(prod, why, score + ((prod.votes.max(0) as f64 + 1.0).ln() * 5.0) as i64));
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
        if query.most > 0 {
            hits.truncate(query.most);
        }
        Ok(hits)
    }

    fn fetch_screenshot(&self, download: &Download, progress: &Progress) -> Result<PathBuf, String> {
        let url = download.url.as_deref().filter(|u| u.starts_with(SCREENSHOTS)).ok_or_else(|| crate::i18n::tr("Limoniter mayn't fetch this file.").to_string())?;
        let place = self.folder.join("files").join(download.entry.to_string()).join(safe_file_name(&download.name));
        if std::fs::metadata(&place).is_ok_and(|m| m.len() > 0) {
            return Ok(place);
        }
        let bytes = self.web.get(url, 8 << 20, progress)?;
        if bytes.is_empty() {
            return Err(crate::i18n::tf!("{} came back empty.", download.name));
        }
        save(&place, &bytes)?;
        Ok(place)
    }

    fn fetch_program(&self, download: &Download, progress: &Progress) -> Result<PathBuf, String> {
        let url = download.url.as_deref().filter(|u| u.starts_with(GET_PREFIX)).ok_or_else(|| download.refused.clone().unwrap_or_else(|| crate::i18n::tr("Limoniter mayn't fetch this file.").to_string()))?;
        let name = safe_file_name(&download.name);
        let packed = matches!(ending(&name).as_str(), "zip" | "lha" | "lzh");
        let folder = self.folder.join("files").join(download.entry.to_string());
        let place = if packed { folder.join(name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem)) } else { folder.join(&name) };
        if let Some(main) = already_here(&place, packed) {
            return Ok(main);
        }
        // scene.org first says whether it has the file, and how big.
        let view = format!("{VIEW_PREFIX}{}", &url[GET_PREFIX.len()..]);
        let said: Value = serde_json::from_slice(&self.web.get(&resolve_url(&view), 1 << 20, &Progress::default())?).map_err(|e| crate::i18n::tf!("scene.org's answer couldn't be read: {e}"))?;
        if said.get("success").and_then(Value::as_bool) != Some(true) {
            return Err(crate::i18n::tf!("scene.org doesn't have {name}."));
        }
        let size = said.get("info").and_then(|i| number(i, "size"));
        if size.is_some_and(|s| s as u64 > MOST_FILE) {
            return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
        }
        progress.begin(Stage::Fetching, size.unwrap_or(0) as u64);
        let bytes = self.web.get(url, MOST_FILE, progress)?;
        if bytes.is_empty() {
            return Err(crate::i18n::tf!("{name} came back empty."));
        }
        if !packed {
            save(&place, &bytes)?;
            return Ok(place);
        }
        let files = unpack(bytes, &name)?;
        // Unpacked beside where it goes, then put there whole.
        let partial = folder.join(format!("{}.part", place.file_name().and_then(|n| n.to_str()).unwrap_or("files")));
        let _ = std::fs::remove_dir_all(&partial);
        for (path, file) in &files {
            save(&partial.join(path), file)?;
        }
        let _ = std::fs::remove_dir_all(&place);
        std::fs::rename(&partial, &place).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", place.display()))?;
        already_here(&place, true).ok_or_else(|| crate::i18n::tf!("There's nothing in {name}."))
    }
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", parent.display()))?;
    }
    let partial = path.with_extension("part");
    std::fs::write(&partial, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", path.display()))?;
    std::fs::rename(&partial, path).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", path.display()))
}

/// The file to open when it was fetched before: the file itself, or the main file of the folder an archive went into.
fn already_here(place: &Path, packed: bool) -> Option<PathBuf> {
    if !packed {
        return std::fs::metadata(place).is_ok_and(|m| m.is_file() && m.len() > 0).then(|| place.to_path_buf());
    }
    let mut files = Vec::new();
    collect(place, &mut files, 0);
    let relative: Vec<PathBuf> = files.iter().filter_map(|f| f.strip_prefix(place).ok().map(Path::to_path_buf)).collect();
    main_file(&relative).map(|m| place.join(m))
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 7 {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect(&path, out, depth + 1);
        } else {
            out.push(path);
        }
    }
}

impl crate::catalogue::Source for Scene {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn name(&self) -> &'static str {
        crate::i18n::tr("Demoscene archive")
    }

    fn credit(&self) -> String {
        crate::i18n::tr("Demoscene archive: productions from Pouët (pouet.net), files from scene.org. From scene.org.").to_string()
    }

    fn machines(&self) -> &'static [&'static str] {
        MACHINES
    }

    fn installed(&self) -> bool {
        true
    }

    fn online(&self) -> bool {
        true
    }

    fn on_request_only(&self) -> bool {
        true
    }

    fn fetch_or_update(&self, _progress: &Progress) -> Result<(), String> {
        Ok(())
    }

    fn summary(&self) -> String {
        crate::i18n::tr("Demos, intros, music disks and diskmags, which were made to be spread: what they are from Pouët, their files from scene.org. Asked on the web only when you search it, open a page or fetch a file.").to_string()
    }

    fn search(&self, query: &Query) -> Result<Vec<Hit>, String> {
        self.find(query)
    }

    fn entry(&self, id: i64) -> Result<Option<Entry>, String> {
        Ok(parse_one(&self.answer(&prod_url(id), PROD_KEPT)?)?.map(|p| entry_of(&p)))
    }

    fn label(&self, id: i64) -> Result<Option<Label>, String> {
        let Some((name, prods)) = parse_group(&self.answer(&group_url(id), PROD_KEPT)?)? else { return Ok(None) };
        let mut works: Vec<Hit> = prods.iter().filter(|p| !p.machines.is_empty()).map(|p| hit_of(p, Why::Author(name.clone()), 0)).collect();
        works.sort_by_key(|h| (h.year, h.title.clone()));
        Ok(Some(Label { source: SOURCE_ID, id, name, kind: Some(crate::i18n::tr("Group").to_string()), country: None, wikipedia: None, site: None, works }))
    }

    fn recognise(&self, _bytes: &[u8], _name: &str) -> Result<Vec<Hit>, String> {
        Ok(Vec::new())
    }

    fn fetch_file(&self, download: &Download, progress: &Progress) -> Result<PathBuf, String> {
        if !download.fetchable {
            return Err(download.refused.clone().unwrap_or_else(|| crate::i18n::tr("Limoniter mayn't fetch this file.").to_string()));
        }
        if download.kind.is_picture() { self.fetch_screenshot(download, progress) } else { self.fetch_program(download, progress) }
    }
}

/// Which recorded answers a canned web has, for the tests: an address's file.
#[cfg(test)]
pub struct Canned {
    pub pages: HashMap<String, PathBuf>,
    pub asked: Mutex<Vec<String>>,
}

#[cfg(test)]
impl Web for Canned {
    fn get(&self, address: &str, most: u64, progress: &Progress) -> Result<Vec<u8>, String> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).push(address.to_string());
        let path = self.pages.get(address).ok_or_else(|| format!("{address}: nothing recorded"))?;
        let (reader, _) = crate::zxdb_import::open(&format!("file://{}", path.display()))?;
        crate::zxdb_import::read_limited(reader, most, progress)
    }
}

#[cfg(test)]
#[path = "scene_tests.rs"]
pub(crate) mod tests;

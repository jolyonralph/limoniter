//! Atari Legend, the Atari ST's database, as one of the catalogue's sources.
//!
//! Atari Legend's people publish their whole database every week as a MariaDB dump (about 5 MB, gzipped) at
//! `atarilegend.com/data/database-dumps/`. It's fetched here when the person asks, never on its own, and converted
//! on this computer into SQLite with the converter ZXDB's dump goes through (`zxdb_import.rs`), leaving out what
//! isn't about games (people's comments, votes, password tokens, submissions) and the e-mail addresses of the people
//! it names. The site also offers a 9 GB archive of its pictures: that is never fetched. A game's screenshots are
//! fetched one at a time, only when one is shown, with a pause between them.
//!
//! What it answers with: games and their other titles, releases (year, publisher, distributors, languages),
//! developers and the people who made them, genres, the disk images' SHA-512 checksums (to name a file by what it
//! holds), magazines, their issues (with the scan Atari Legend links to at archive.org) and what each issue's index
//! says about which game is on which page.
//!
//! The data is under the Creative Commons Attribution-NonCommercial-ShareAlike 4.0 licence (see
//! `data/licences/CC-BY-NC-SA-4.0.txt`): Limoniter shows "Atari Legend (CC BY-NC-SA 4.0)" wherever it's shown, and the
//! converted copy stays on the person's computer.
//!
//! In what's shown, a person's number is the negative of their number at Atari Legend, so that a company's and a
//! person's numbers (`Label::id`) can't be mixed up.

use crate::catalogue::{
    Availability, Credit, Download, Entry, FileKind, Hit, Issue, Label, LabelRef, Magazine, Note, Progress, Query, Reference, Release, Stage, Status, TypeIn, Why,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How Atari Legend's licence is kept to, shown wherever its data is.
pub const LICENCE: &str = include_str!("../data/licences/CC-BY-NC-SA-4.0.txt");
pub const SOURCE_ID: &str = "atarilegend";
pub const NAME: &str = "Atari Legend";
/// The directory listing the dumps are in.
pub const DUMPS_URL: &str = "https://www.atarilegend.com/data/database-dumps/";
/// Where a game's screenshots are: `/games/<slug>/screenshot-<number>.<ending>`.
pub const SITE: &str = "https://www.atarilegend.com/games/";
/// The version of Limoniter's conversion: a database converted differently is fetched again.
pub const FORMAT: &str = "1";
/// How often the web is asked whether there's a newer dump, in seconds: a week (the site makes one weekly).
pub const CHECK_EVERY: u64 = 7 * 24 * 3600;
/// The most a dump may be (they are about 5 MB), so that nothing else is ever taken for one.
const MOST_DUMP: u64 = 64 << 20;
const MOST_SCREENSHOT: u64 = 8 << 20;
/// The pause between two fetches of screenshots, so the site isn't hurried.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(700);
const MOST_HITS: usize = 200;
const MACHINES: [&str; 1] = ["atarist"];

type Answer<T> = Result<T, String>;

/// Where it's kept: `atarilegend` in Limoniter's data folder.
pub fn folder() -> Option<PathBuf> {
    crate::settings::data_folder().map(|f| f.join("atarilegend"))
}

pub fn database_path(folder: &Path) -> PathBuf {
    folder.join("atarilegend.sqlite")
}

/// What Limoniter has learnt itself, kept apart so that a newer dump keeps it (magazines' PDFs the person said were
/// an issue).
fn known_path(folder: &Path) -> PathBuf {
    folder.join("known-issues.sqlite")
}

fn problem(e: rusqlite::Error) -> String {
    crate::i18n::tf!("Atari Legend couldn't be read: {e}")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---------- Fetching ----------

/// What's kept beside the database (`atarilegend.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    /// The dump's date ("2026-12-06"), from its name.
    #[serde(default)]
    pub version: Option<String>,
    /// When the web was last asked about a newer dump, in seconds since 1970.
    #[serde(default)]
    pub checked: u64,
}

fn kept_path(folder: &Path) -> PathBuf {
    folder.join("atarilegend.json")
}

pub fn kept(folder: &Path) -> Kept {
    std::fs::read(kept_path(folder)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn keep(folder: &Path, kept: &Kept) -> Answer<()> {
    std::fs::write(kept_path(folder), serde_json::to_string_pretty(kept).unwrap_or_default()).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", kept_path(folder).display()))
}

/// The newest dump in the site's listing: its date and its address. Only a name that is a date and `.sql.gz` counts,
/// so the users' tables' file and the pictures' archive are never taken.
pub fn newest_dump(listing: &str) -> Answer<(String, String)> {
    let page = crate::catalogue_dat::read_page(listing)?;
    let links = regex::Regex::new(r#"href="((\d{4}-\d{2}-\d{2})\.sql\.gz)""#).map_err(|e| e.to_string())?;
    // The dates are all in one form, so the newest is the greatest.
    let (name, date) = links.captures_iter(&page).map(|c| (c[1].to_string(), c[2].to_string())).max_by(|a, b| a.1.cmp(&b.1)).ok_or_else(|| crate::i18n::tr("Atari Legend's list of dumps wasn't what was expected.").to_string())?;
    Ok((date, crate::catalogue_dat::resolve(listing, &name)))
}

/// Asks the web, when it's due, whether there's a newer dump than the one here: its date, if so. Not due, it answers
/// None without asking. The asking is remembered either way, so it's at most once a week.
pub fn check_for_update(folder: &Path, listing: &str, now: u64) -> Answer<Option<String>> {
    if !database_path(folder).is_file() {
        return Ok(None);
    }
    let mut here = kept(folder);
    if now.saturating_sub(here.checked) < CHECK_EVERY {
        return Ok(None);
    }
    here.checked = now;
    let newest = newest_dump(listing);
    keep(folder, &here)?;
    let (date, _) = newest?;
    Ok(here.version.as_deref().is_none_or(|v| date.as_str() > v).then_some(date))
}

/// The tables kept: what's about games, people, companies, disks, pictures and magazines. The rest (comments, votes,
/// submissions, password tokens, the site's news and menus) is read past.
const KEPT_TABLES: [&str; 28] = [
    "games", "game_akas", "game_series", "genres", "game_genre", "game_releases", "game_release_akas", "game_release_distributor", "game_release_language", "languages", "companies", "game_developer", "developer_roles", "individuals", "game_individual", "individual_roles", "media", "media_types", "dumps", "screenshots", "game_screenshot", "magazines", "magazine_issues", "magazine_indices", "magazine_index_types", "locations", "systems", "game_release_system_enhanced",
];

/// Converts an Atari Legend dump (gzipped, as the site has it, or already unpacked) into a database at `target`.
pub fn convert_gz(gz: &Path, target: &Path, version: Option<&str>, progress: &Progress) -> Answer<crate::zxdb_import::Converted> {
    use std::io::BufRead;
    let file = std::fs::File::open(gz).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", gz.display()))?;
    let size = file.metadata().map_or(0, |m| m.len());
    progress.begin(Stage::Converting, size);
    let mut input = std::io::BufReader::new(file);
    let gzipped = input.fill_buf().map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", gz.display()))?.starts_with(&[0x1f, 0x8b]);
    let counted = crate::zxdb_import::Counted { input, progress, done: 0 };
    if gzipped { convert_stream(crate::zxdb_import::gunzip(counted)?, target, version, progress) } else { convert_stream(counted, target, version, progress) }
}

/// Converts a dump that's already unpacked.
pub fn convert_stream(dump: impl std::io::Read, target: &Path, version: Option<&str>, progress: &Progress) -> Answer<crate::zxdb_import::Converted> {
    let finish = |db: &Connection, tables: &HashMap<String, crate::zxdb_import::Table>, converted: &crate::zxdb_import::Converted| add_own_tables(db, tables, version, converted);
    crate::zxdb_import::convert_stream(dump, target, progress, &crate::zxdb_import::Profile { required: "games", keep: &|t| KEPT_TABLES.contains(&t), finish: &finish })
}

/// Limoniter's own tables: what's known about the conversion and the search index; and the people's e-mail
/// addresses taken out.
fn add_own_tables(db: &Connection, tables: &HashMap<String, crate::zxdb_import::Table>, version: Option<&str>, converted: &crate::zxdb_import::Converted) -> rusqlite::Result<bool> {
    let has = |name: &str| tables.contains_key(name);
    let fts = crate::zxdb_import::has_fts5(db);
    db.execute_batch("CREATE TABLE lim_meta (key TEXT PRIMARY KEY, value TEXT);")?;
    if fts {
        db.execute_batch("CREATE VIRTUAL TABLE lim_search USING fts5(text, kind UNINDEXED, ref UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');")?;
    } else {
        db.execute_batch("CREATE TABLE lim_search (text TEXT NOT NULL, kind TEXT NOT NULL, ref INTEGER NOT NULL, words TEXT NOT NULL);")?;
    }
    let mut sources = vec![("games", "g", "id", "name")];
    for (table, kind, number, text) in [("game_akas", "a", "game_id", "name"), ("companies", "c", "id", "name"), ("individuals", "i", "id", "name"), ("magazines", "m", "id", "name")] {
        if has(table) {
            sources.push((table, kind, number, text));
        }
    }
    {
        let mut add = db.prepare(if fts { "INSERT INTO lim_search (text, kind, ref) VALUES (?1, ?2, ?3)" } else { "INSERT INTO lim_search (text, kind, ref, words) VALUES (?1, ?2, ?3, ?4)" })?;
        for (table, kind, number, column) in sources {
            let mut rows = db.prepare(&format!("SELECT \"{number}\", \"{column}\" FROM \"{table}\""))?;
            let found: Vec<(i64, String)> = rows.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get::<_, Option<String>>(1)?.unwrap_or_default())))?.collect::<Result<_, _>>()?;
            for (id, text) in found {
                if text.trim().is_empty() {
                    continue;
                }
                if fts {
                    add.execute(params![text, kind, id])?;
                } else {
                    add.execute(params![text, kind, id, format!(" {} ", crate::zxdb::words(&text).join(" "))])?;
                }
            }
        }
    }
    if has("dumps") {
        db.execute_batch("CREATE INDEX lim_dumps_sha512 ON dumps (sha512) WHERE sha512 IS NOT NULL;")?;
    }
    if has("individuals") {
        // People's e-mail addresses are theirs: not kept.
        db.execute_batch("ALTER TABLE individuals DROP COLUMN email;")?;
    }
    for (key, value) in [
        ("format", Some(FORMAT.to_string())),
        ("search", Some(if fts { "fts5" } else { "plain" }.to_string())),
        ("version", version.map(str::to_string)),
        ("converted", Some(now().to_string())),
        ("rows", Some(converted.rows.to_string())),
    ] {
        db.execute("INSERT INTO lim_meta (key, value) VALUES (?1, ?2)", params![key, value])?;
    }
    Ok(fts)
}

/// Fetches the newest dump and converts it into a temporary database in `folder`, ready for `install`.
pub fn fetch_and_convert(folder: &Path, listing: &str, progress: &Progress) -> Answer<(PathBuf, Kept)> {
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("The Atari Legend folder couldn't be made: {e}"))?;
    progress.begin(Stage::Starting, 0);
    let (date, address) = newest_dump(listing)?;
    let gz = folder.join("dump.sql.gz");
    crate::zxdb_import::fetch_to_file(&address, &gz, MOST_DUMP, progress)?;
    let temp = folder.join("atarilegend.sqlite.new");
    let converted = convert_gz(&gz, &temp, Some(&date), progress);
    let _ = std::fs::remove_file(&gz);
    if let Err(e) = converted {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok((temp, Kept { version: Some(date), checked: now() }))
}

/// Puts a converted database in place of the one here (which must not be open), and keeps what's known about it.
pub fn install(temp: &Path, folder: &Path, kept: &Kept) -> Answer<()> {
    let target = database_path(folder);
    let mut tries = 0;
    loop {
        match std::fs::rename(temp, &target) {
            Ok(()) => break,
            // Windows may still be letting go of the old file for a moment.
            Err(_) if tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => {
                let _ = std::fs::remove_file(temp);
                return Err(crate::i18n::tf!("The new Atari Legend couldn't be put in place of the old one: {e}"));
            }
        }
    }
    keep(folder, kept)
}

// ---------- Asking ----------

/// "1991-09-01" as year, month, day.
fn ymd(text: Option<&str>) -> (Option<i32>, Option<u32>, Option<u32>) {
    let Some(text) = text else { return (None, None, None) };
    let mut parts = text.split('-');
    let year = parts.next().and_then(|y| y.parse::<i32>().ok()).filter(|y| *y > 0);
    // A month or a day of 0 means it isn't known.
    let month = parts.next().and_then(|m| m.parse::<u32>().ok()).filter(|m| (1..=12).contains(m));
    let day = parts.next().and_then(|d| d.parse::<u32>().ok()).filter(|d| (1..=31).contains(d));
    (year, month, day)
}

/// Atari Legend as one of the catalogue's sources: one database kept open, opened when first asked.
pub struct AtariLegend {
    folder: PathBuf,
    db: Mutex<Option<Connection>>,
    /// The listing the dumps are fetched from (the tests point it at a file).
    listing: String,
}

impl AtariLegend {
    pub fn new(folder: PathBuf) -> AtariLegend {
        AtariLegend::with_address(folder, DUMPS_URL)
    }

    pub fn with_address(folder: PathBuf, listing: &str) -> AtariLegend {
        AtariLegend { folder, db: Mutex::new(None), listing: listing.to_string() }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Works with the open database, opening it first if need be.
    fn with<T>(&self, work: impl FnOnce(&Connection) -> Answer<T>) -> Answer<T> {
        let mut held = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() {
            let path = database_path(&self.folder);
            if !path.is_file() {
                return Err(crate::i18n::tr("Atari Legend hasn't been fetched yet.").to_string());
            }
            let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(problem)?;
            if meta(&db, "format").as_deref() != Some(FORMAT) {
                return Err(crate::i18n::tr("This copy of Atari Legend was converted differently; please fetch it again.").to_string());
            }
            *held = Some(db);
        }
        work(held.as_ref().expect("opened just now"))
    }

    fn known(&self) -> Answer<Connection> {
        let known = Connection::open(known_path(&self.folder)).map_err(problem)?;
        let _ = known.busy_timeout(std::time::Duration::from_secs(2));
        known.execute_batch("CREATE TABLE IF NOT EXISTS known_issues (md5 TEXT PRIMARY KEY, size INTEGER, issue_id INTEGER NOT NULL);").map_err(problem)?;
        Ok(known)
    }
}

fn meta(db: &Connection, key: &str) -> Option<String> {
    db.query_row("SELECT value FROM lim_meta WHERE key = ?1", [key], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
}

/// A game as a hit: its title, the year of its first release, its first publisher and genre, and whether a disk image
/// of it is recorded.
fn hit(db: &Connection, id: i64, why: Why, score: i64) -> Answer<Option<Hit>> {
    let row = db
        .query_row(
            "SELECT g.name,
                    (SELECT r.date FROM game_releases r WHERE r.game_id = g.id AND r.date IS NOT NULL ORDER BY r.date LIMIT 1),
                    (SELECT c.name FROM game_releases r JOIN companies c ON c.id = r.company_id WHERE r.game_id = g.id ORDER BY r.date IS NULL, r.date, r.id LIMIT 1),
                    (SELECT ge.name FROM game_genre gg JOIN genres ge ON ge.id = gg.genre_id WHERE gg.game_id = g.id ORDER BY ge.id LIMIT 1),
                    EXISTS (SELECT 1 FROM dumps d JOIN media m ON m.id = d.media_id JOIN game_releases r ON r.id = m.game_release_id WHERE r.game_id = g.id)
             FROM games g WHERE g.id = ?1",
            [id],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, bool>(4)?)),
        )
        .optional()
        .map_err(problem)?;
    let Some((name, date, publisher, genre, dumped)) = row else { return Ok(None) };
    Ok(Some(Hit {
        source: SOURCE_ID,
        id,
        title: name.unwrap_or_default(),
        year: ymd(date.as_deref()).0,
        publisher,
        machine: Some(crate::i18n::tr("Atari ST").to_string()),
        machines: vec!["atarist"],
        genre,
        availability: availability(dumped),
        screen: None,
        why,
        score,
    }))
}

/// Whether a game's disk image is recorded, in Atari Legend's terms: Limoniter never fetches one.
fn availability(dumped: bool) -> Availability {
    if dumped {
        Availability { status: Status::Elsewhere, text: crate::i18n::tr("A disk image of it is recorded at Atari Legend").to_string() }
    } else {
        Availability { status: Status::Unknown, text: crate::i18n::tr("Atari Legend has no disk image of it").to_string() }
    }
}

/// The games a company published, distributed or developed.
fn games_of_company(db: &Connection, company: i64) -> Answer<Vec<i64>> {
    let mut statement = db
        .prepare_cached(
            "SELECT game_id FROM game_releases WHERE company_id = ?1
             UNION SELECT r.game_id FROM game_release_distributor d JOIN game_releases r ON r.id = d.game_release_id WHERE d.company_id = ?1
             UNION SELECT game_id FROM game_developer WHERE company_id = ?1",
        )
        .map_err(problem)?;
    statement.query_map([company], |r| r.get(0)).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)
}

fn games_of_person(db: &Connection, person: i64) -> Answer<Vec<i64>> {
    let mut statement = db.prepare_cached("SELECT DISTINCT game_id FROM game_individual WHERE individual_id = ?1").map_err(problem)?;
    statement.query_map([person], |r| r.get(0)).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)
}

fn matches(db: &Connection, words: &[String]) -> Answer<Vec<(String, i64, String)>> {
    let read = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?));
    if meta(db, "search").as_deref() == Some("fts5") {
        let wanted = words.iter().map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ");
        let mut statement = db.prepare_cached("SELECT kind, ref, text FROM lim_search WHERE lim_search MATCH ?1 ORDER BY rank LIMIT 5000").map_err(problem)?;
        return statement.query_map([wanted], read).map_err(problem)?.collect::<Result<_, _>>().map_err(problem);
    }
    let conditions = (1..=words.len()).map(|n| format!("words LIKE ?{n}")).collect::<Vec<_>>().join(" AND ");
    let mut statement = db.prepare(&format!("SELECT kind, ref, text FROM lim_search WHERE {conditions} LIMIT 5000")).map_err(problem)?;
    let patterns: Vec<String> = words.iter().map(|w| format!("% {w}%")).collect();
    statement.query_map(rusqlite::params_from_iter(patterns.iter()), read).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)
}

fn search(db: &Connection, query: &Query) -> Answer<Vec<Hit>> {
    if query.machine.as_deref().is_some_and(|m| m != "atarist") || query.type_ins_only {
        return Ok(Vec::new());
    }
    let most = if query.most == 0 { MOST_HITS } else { query.most.min(5000) };
    let words = crate::zxdb::words(&query.text);
    // Each game's best score so far, and why.
    let mut found: HashMap<i64, (i64, Why)> = HashMap::new();
    let mut add = |id: i64, score: i64, why: Why| {
        let entry = found.entry(id).or_insert((score, why.clone()));
        if score > entry.0 {
            *entry = (score, why);
        }
    };
    if words.is_empty() {
        let mut statement = db.prepare("SELECT id FROM games ORDER BY name LIMIT 5000").map_err(problem)?;
        for id in statement.query_map([], |r| r.get::<_, i64>(0)).map_err(problem)? {
            add(id.map_err(problem)?, 0, Why::Listed);
        }
    } else {
        let whole = words.concat();
        let title_score = |text: &str| {
            let key = crate::zxdb::title_key(text);
            if key == whole { 1000 } else if key.starts_with(&whole) { 500 } else { 300 }
        };
        for (kind, id, text) in matches(db, &words)? {
            match kind.as_str() {
                "g" => add(id, title_score(&text), Why::Title),
                "a" => add(id, title_score(&text) - 50, Why::Alias(text)),
                "c" => {
                    for game in games_of_company(db, id)? {
                        add(game, 100, Why::Publisher(text.clone()));
                    }
                }
                "i" => {
                    for game in games_of_person(db, id)? {
                        add(game, 100, Why::Author(text.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    let genre = query.genre.as_deref().map(str::to_lowercase);
    let mut hits = Vec::new();
    for (id, (score, why)) in found {
        let Some(hit) = hit(db, id, why, score)? else { continue };
        if genre.as_deref().is_some_and(|g| !hit.genre.as_deref().is_some_and(|h| h.to_lowercase().starts_with(g))) {
            continue;
        }
        if query.years.is_some_and(|(from, to)| !hit.year.is_some_and(|y| (from..=to).contains(&y))) {
            continue;
        }
        if !query.status.is_empty() && !query.status.contains(&hit.availability.status) {
            continue;
        }
        hits.push(hit);
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())).then(a.id.cmp(&b.id)));
    hits.truncate(most);
    Ok(hits)
}

fn screenshot_address(slug: &str, id: i64, ending: &str) -> String {
    format!("{SITE}{slug}/screenshot-{id}.{ending}")
}

fn entry(db: &Connection, id: i64) -> Answer<Option<Entry>> {
    let game = db
        .query_row("SELECT name, slug, players_same_machine, players_multiple_machines, game_series_id, made_with_ai FROM games WHERE id = ?1", [id], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, Option<i64>>(4)?, r.get::<_, Option<i64>>(5)?))
        })
        .optional()
        .map_err(problem)?;
    let Some((name, slug, players, players_machines, series, made_with_ai)) = game else { return Ok(None) };
    let strings = |sql: &str| -> Answer<Vec<String>> { db.prepare(sql).map_err(problem)?.query_map([id], |r| r.get::<_, Option<String>>(0)).map_err(problem)?.map(|r| r.map(Option::unwrap_or_default).map_err(problem)).collect() };
    let genres = strings("SELECT ge.name FROM game_genre gg JOIN genres ge ON ge.id = gg.genre_id WHERE gg.game_id = ?1 ORDER BY ge.id")?;
    let aliases = strings("SELECT name FROM game_akas WHERE game_id = ?1 AND name IS NOT NULL ORDER BY id")?;

    // Releases: the original (earliest) first.
    struct Raw {
        id: i64,
        name: Option<String>,
        date: Option<String>,
        license: Option<String>,
        kind: Option<String>,
        company: Option<(i64, String)>,
        status: Option<String>,
        notes: Option<String>,
    }
    let raws: Vec<Raw> = db
        .prepare("SELECT r.id, r.name, r.date, r.license, r.type, r.company_id, c.name, r.status, r.notes FROM game_releases r LEFT JOIN companies c ON c.id = r.company_id WHERE r.game_id = ?1 ORDER BY r.date IS NULL, r.date, r.id")
        .map_err(problem)?
        .query_map([id], |r| {
            let company = match (r.get::<_, Option<i64>>(5)?, r.get::<_, Option<String>>(6)?) {
                (Some(id), Some(name)) => Some((id, name)),
                _ => None,
            };
            Ok(Raw { id: r.get(0)?, name: r.get(1)?, date: r.get(2)?, license: r.get(3)?, kind: r.get(4)?, company, status: r.get(7)?, notes: r.get(8)? })
        })
        .map_err(problem)?
        .collect::<Result<_, _>>()
        .map_err(problem)?;
    let mut releases = Vec::new();
    let mut notes = Vec::new();
    let mut languages: Vec<String> = Vec::new();
    for (number, raw) in raws.iter().enumerate() {
        let (year, month, day) = ymd(raw.date.as_deref());
        let mut publishers: Vec<LabelRef> = raw.company.iter().map(|(id, name)| LabelRef { id: *id, name: name.clone() }).collect();
        let distributors: Vec<LabelRef> = db
            .prepare("SELECT c.id, c.name FROM game_release_distributor d JOIN companies c ON c.id = d.company_id WHERE d.game_release_id = ?1 ORDER BY c.name")
            .map_err(problem)?
            .query_map([raw.id], |r| Ok(LabelRef { id: r.get(0)?, name: r.get::<_, Option<String>>(1)?.unwrap_or_default() }))
            .map_err(problem)?
            .collect::<Result<_, _>>()
            .map_err(problem)?;
        let spoken: Vec<String> = db
            .prepare("SELECT l.name FROM game_release_language gl JOIN languages l ON l.id = gl.language_id WHERE gl.game_release_id = ?1 ORDER BY l.name")
            .map_err(problem)?
            .query_map([raw.id], |r| r.get::<_, Option<String>>(0))
            .map_err(problem)?
            .filter_map(|r| r.ok().flatten())
            .collect();
        for language in &spoken {
            if !languages.contains(language) {
                languages.push(language.clone());
            }
        }
        // Distributors are listed after the publisher, as they are on the site.
        let known: Vec<i64> = publishers.iter().map(|p| p.id).collect();
        publishers.extend(distributors.into_iter().filter(|d| !known.contains(&d.id)));
        let described: Vec<String> = [raw.name.clone().filter(|n| !n.is_empty()), raw.kind.clone(), raw.license.clone(), raw.status.clone(), (!spoken.is_empty()).then(|| spoken.join(", ")), raw.notes.clone().filter(|n| !n.trim().is_empty())].into_iter().flatten().collect();
        if !described.is_empty() {
            let which = crate::catalogue::date_words(year, month, day);
            notes.push(Note { kind: crate::i18n::tf!("Release {}", number + 1), text: if which.is_empty() { described.join("; ") } else { format!("{which}: {}", described.join("; ")) } });
        }
        releases.push(Release { number: number as i64, year, month, day, publishers, price: None });
    }
    let year = releases.iter().find_map(|r| r.year);

    // Who made it: developers (companies), then people.
    let mut authors: Vec<Credit> = Vec::new();
    {
        let mut statement = db
            .prepare("SELECT c.id, c.name, dr.name FROM game_developer gd JOIN companies c ON c.id = gd.company_id LEFT JOIN developer_roles dr ON dr.id = gd.developer_role_id WHERE gd.game_id = ?1 ORDER BY c.name")
            .map_err(problem)?;
        for row in statement.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<String>>(2)?))).map_err(problem)? {
            let (company, name, role) = row.map_err(problem)?;
            match authors.iter_mut().find(|a| a.label.id == company) {
                Some(existing) => existing.roles.extend(role),
                None => authors.push(Credit { label: LabelRef { id: company, name }, team: None, roles: role.into_iter().collect() }),
            }
        }
        let mut statement = db
            .prepare("SELECT i.id, i.name, ir.name FROM game_individual gi JOIN individuals i ON i.id = gi.individual_id LEFT JOIN individual_roles ir ON ir.id = gi.individual_role_id WHERE gi.game_id = ?1 ORDER BY gi.id")
            .map_err(problem)?;
        for row in statement.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<String>>(2)?))).map_err(problem)? {
            let (person, name, role) = row.map_err(problem)?;
            match authors.iter_mut().find(|a| a.label.id == -person) {
                Some(existing) => existing.roles.extend(role),
                None => authors.push(Credit { label: LabelRef { id: -person, name }, team: None, roles: role.into_iter().collect() }),
            }
        }
    }

    // Pictures and disk images.
    let mut downloads: Vec<Download> = Vec::new();
    if let Some(slug) = slug.as_deref().filter(|s| !s.is_empty()) {
        let mut statement = db.prepare("SELECT s.id, s.imgext FROM game_screenshot gs JOIN screenshots s ON s.id = gs.screenshot_id WHERE gs.game_id = ?1 ORDER BY s.id").map_err(problem)?;
        for row in statement.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))).map_err(problem)? {
            let (shot, ending) = row.map_err(problem)?;
            let ending = ending.unwrap_or_else(|| "png".to_string());
            let address = screenshot_address(slug, shot, &ending);
            downloads.push(Download {
                id: shot,
                entry: id,
                kind: FileKind::RunningScreen,
                kind_text: crate::i18n::tr("Screenshot").to_string(),
                machine: None,
                size: None,
                md5: None,
                link: address.clone(),
                url: Some(address),
                name: format!("screenshot-{shot}.{ending}"),
                fetchable: true,
                refused: None,
                release: 0,
                year,
                demo: false,
                border: None,
                comments: None,
            });
        }
    }
    {
        let mut statement = db
            .prepare(
                "SELECT d.id, d.format, d.sha512, d.size, d.notes, m.label, mt.name FROM dumps d JOIN media m ON m.id = d.media_id JOIN game_releases r ON r.id = m.game_release_id LEFT JOIN media_types mt ON mt.id = m.media_type_id WHERE r.game_id = ?1 ORDER BY d.id",
            )
            .map_err(problem)?;
        for row in statement
            .query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?)))
            .map_err(problem)?
        {
            let (dump, format, sha512, size, notes, label, media) = row.map_err(problem)?;
            let ending = format.unwrap_or_default();
            let called = label.filter(|l| !l.is_empty()).unwrap_or_else(|| name.clone().unwrap_or_default());
            downloads.push(Download {
                id: dump,
                entry: id,
                kind: FileKind::Disk,
                kind_text: media.unwrap_or_else(|| crate::i18n::tr("Disk image").to_string()),
                machine: Some(crate::i18n::tr("Atari ST").to_string()),
                size: size.map(|s| s.max(0) as u64),
                md5: None,
                link: String::new(),
                url: None,
                name: format!("{called}.{ending}"),
                fetchable: false,
                refused: Some(crate::i18n::tr("Atari Legend's disk images aren't fetched by Limoniter; its list records them so a file can be named.").to_string()),
                release: 0,
                year,
                demo: false,
                border: None,
                comments: [sha512.map(|s| format!("SHA-512 {s}")), notes.filter(|n| !n.trim().is_empty())].into_iter().flatten().reduce(|a, b| format!("{a}; {b}")),
            });
        }
    }

    // Where magazines wrote about it.
    let references: Vec<Reference> = {
        let mut statement = db
            .prepare(
                "SELECT i.id, i.issue, i.label, i.published, m.id, m.name, mi.page, t.name FROM magazine_indices mi JOIN magazine_issues i ON i.id = mi.magazine_issue_id JOIN magazines m ON m.id = i.magazine_id LEFT JOIN magazine_index_types t ON t.id = mi.magazine_index_type_id WHERE mi.game_id = ?1 ORDER BY i.published IS NULL, i.published, mi.page",
            )
            .map_err(problem)?;
        let rows = statement
            .query_map([id], |r| {
                let (year, month, _) = ymd(r.get::<_, Option<String>>(3)?.as_deref());
                let number: Option<i64> = r.get(1)?;
                let label: Option<String> = r.get(2)?;
                let kind: Option<String> = r.get(7)?;
                let kind = kind.unwrap_or_else(|| "Review".to_string());
                Ok(Reference {
                    type_in: is_type_in(&kind),
                    kind,
                    magazine_id: r.get(4)?,
                    magazine: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    issue_id: r.get(0)?,
                    issue: label.filter(|l| !l.is_empty()).or_else(|| number.map(|n| n.to_string())).unwrap_or_default(),
                    year,
                    month,
                    page: r.get::<_, Option<i64>>(6)?.map_or(0, |p| p.max(0) as u32),
                    page_url: None,
                    issue_pdf: None,
                    original: false,
                })
            })
            .map_err(problem)?;
        rows.collect::<Result<_, _>>().map_err(problem)?
    };

    if let Some(series) = series.filter(|s| *s > 0)
        && let Some(series_name) = db.query_row("SELECT name FROM game_series WHERE id = ?1", [series], |r| r.get::<_, Option<String>>(0)).optional().map_err(problem)?.flatten()
    {
        notes.insert(0, Note { kind: crate::i18n::tr("Series").to_string(), text: series_name });
    }
    if made_with_ai.unwrap_or(0) != 0 {
        notes.push(Note { kind: crate::i18n::tr("Note").to_string(), text: crate::i18n::tr("Atari Legend says this was made with the help of AI.").to_string() });
    }
    let dumped = downloads.iter().any(|d| d.kind == FileKind::Disk);
    Ok(Some(Entry {
        source: SOURCE_ID,
        id,
        title: name.unwrap_or_default(),
        machine: Some(crate::i18n::tr("Atari ST").to_string()),
        machines: vec!["atarist"],
        year,
        genre: genres.first().cloned(),
        players: players.or(players_machines).map(|p| p.max(0) as u32).filter(|p| *p > 0),
        language: (!languages.is_empty()).then(|| languages.join(", ")),
        availability: availability(dumped),
        authors,
        releases,
        aliases,
        downloads,
        references,
        relations: Vec::new(),
        remakes: Vec::new(),
        notes,
    }))
}

/// Whether an index's kind of mention is a program printed to be typed in.
fn is_type_in(kind: &str) -> bool {
    let kind = kind.to_lowercase();
    kind.contains("type-in") || kind.contains("type in") || kind.contains("listing")
}

fn label(db: &Connection, id: i64) -> Answer<Option<Label>> {
    let (name, kind, games, why): (String, &str, Vec<i64>, fn(String) -> Why) = if id > 0 {
        let Some(name) = db.query_row("SELECT name FROM companies WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0)).optional().map_err(problem)?.flatten() else { return Ok(None) };
        (name, "Company", games_of_company(db, id)?, Why::Publisher)
    } else {
        let Some(name) = db.query_row("SELECT name FROM individuals WHERE id = ?1", [-id], |r| r.get::<_, Option<String>>(0)).optional().map_err(problem)?.flatten() else { return Ok(None) };
        (name, "Person", games_of_person(db, -id)?, Why::Author)
    };
    let mut works: Vec<Hit> = Vec::new();
    for game in games {
        works.extend(hit(db, game, why(name.clone()), 0)?);
    }
    works.sort_by(|a, b| a.year.cmp(&b.year).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    Ok(Some(Label { source: SOURCE_ID, id, name, kind: Some(kind.to_string()), country: None, wikipedia: None, site: None, works }))
}

fn magazines(db: &Connection) -> Answer<Vec<Magazine>> {
    let mut statement = db
        .prepare("SELECT m.id, m.name, l.iso2, (SELECT COUNT(*) FROM magazine_issues i WHERE i.magazine_id = m.id) FROM magazines m LEFT JOIN locations l ON l.id = m.location_id ORDER BY m.name")
        .map_err(problem)?;
    let rows = statement
        .query_map([], |r| Ok(Magazine { source: SOURCE_ID, id: r.get(0)?, name: r.get::<_, Option<String>>(1)?.unwrap_or_default(), country: r.get(2)?, language: None, kind: None, site: None, issues: r.get::<_, i64>(3)?.max(0) as u32 }))
        .map_err(problem)?;
    rows.collect::<Result<_, _>>().map_err(problem)
}

const ISSUE_COLUMNS: &str = "i.id, i.magazine_id, m.name, i.issue, i.label, i.published, i.archiveorg_url, i.alternate_url";

fn issue_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Issue> {
    let (year, month, day) = ymd(row.get::<_, Option<String>>(5)?.as_deref());
    let id: i64 = row.get(0)?;
    let mut files = Vec::new();
    for (n, (link, text)) in [(row.get::<_, Option<String>>(6)?, "Scan at archive.org"), (row.get::<_, Option<String>>(7)?, "Another copy")].into_iter().enumerate() {
        if let Some(link) = link.filter(|l| l.starts_with("http")) {
            files.push(Download {
                id: id * 10 + n as i64,
                entry: 0,
                kind: FileKind::Link,
                kind_text: crate::i18n::tr(text).to_string(),
                machine: None,
                size: None,
                md5: None,
                link: link.clone(),
                url: Some(link.clone()),
                name: link,
                fetchable: false,
                refused: None,
                release: 0,
                year,
                demo: false,
                border: None,
                comments: None,
            });
        }
    }
    Ok(Issue {
        source: SOURCE_ID,
        id,
        magazine_id: row.get(1)?,
        magazine: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        number: row.get::<_, Option<i64>>(3)?.map(|n| n as i32),
        volume: None,
        year,
        month,
        day,
        special: row.get::<_, Option<String>>(4)?.filter(|l| !l.is_empty()),
        supplement: None,
        cover_page: 1,
        pdf: None,
        translation: None,
        page_pattern: None,
        files,
    })
}

fn issues(db: &Connection, magazine: i64) -> Answer<Vec<Issue>> {
    let mut statement = db
        .prepare(&format!("SELECT {ISSUE_COLUMNS} FROM magazine_issues i JOIN magazines m ON m.id = i.magazine_id WHERE i.magazine_id = ?1 ORDER BY i.published IS NULL, i.published, i.issue, i.id"))
        .map_err(problem)?;
    statement.query_map([magazine], issue_of).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)
}

fn issue(db: &Connection, id: i64) -> Answer<Option<Issue>> {
    db.query_row(&format!("SELECT {ISSUE_COLUMNS} FROM magazine_issues i JOIN magazines m ON m.id = i.magazine_id WHERE i.id = ?1"), [id], issue_of).optional().map_err(problem)
}

fn find_issue(db: &Connection, magazine: &str, number: Option<i32>, year: Option<i32>, month: Option<u32>) -> Answer<Vec<Issue>> {
    use crate::zxdb::{likeness, magazine_key};
    let wanted = magazine_key(magazine);
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut candidates: Vec<(f64, Magazine)> = magazines(db)?.into_iter().map(|m| (likeness(&wanted, &magazine_key(&m.name)), m)).filter(|(l, _)| *l >= 0.5).collect();
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    candidates.truncate(3);
    let mut found: Vec<(f64, Issue)> = Vec::new();
    for (likeness, magazine) in candidates {
        for issue in issues(db, magazine.id)? {
            let mut score = likeness * 100.0;
            if let Some(number) = number {
                score += if issue.number == Some(number) { 50.0 } else { -60.0 };
            }
            if let Some(year) = year {
                score += match issue.year {
                    Some(y) if y == year => 20.0,
                    Some(_) => -30.0,
                    None => 0.0,
                };
            }
            if let Some(month) = month {
                score += match issue.month {
                    Some(m) if m == month => 10.0,
                    Some(_) => -10.0,
                    None => 0.0,
                };
            }
            found.push((score, issue));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.truncate(10);
    Ok(found.into_iter().map(|(_, issue)| issue).collect())
}

/// The games an issue's index lists on pages, for the kinds of mention that are programs to type in (Atari Legend's
/// own kinds are reviews, previews, news, tutorials... none says "type-in" today, so this is empty until it does).
fn type_ins(db: &Connection, issue: i64) -> Answer<Vec<TypeIn>> {
    let mut statement = db
        .prepare("SELECT mi.game_id, mi.page, t.name FROM magazine_indices mi JOIN magazine_index_types t ON t.id = mi.magazine_index_type_id WHERE mi.magazine_issue_id = ?1 AND mi.game_id > 0 ORDER BY mi.page, mi.id")
        .map_err(problem)?;
    let rows: Vec<(i64, Option<i64>, String)> = statement.query_map([issue], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)?;
    let mut out = Vec::new();
    for (game, page, kind) in rows {
        if !is_type_in(&kind) {
            continue;
        }
        if let Some(entry) = entry(db, game)? {
            out.push(TypeIn { page: page.map_or(0, |p| p.max(0) as u32), kind, entry });
        }
    }
    Ok(out)
}

/// What an issue's index says, in page order: every game it lists with the page and what kind of mention it is. For
/// finding where a game was written about in an issue.
pub fn index_of(db_folder: &Path, issue: i64) -> Answer<Vec<(u32, String, i64, String)>> {
    let db = Connection::open_with_flags(database_path(db_folder), OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(problem)?;
    let mut statement = db
        .prepare("SELECT mi.page, t.name, g.id, g.name FROM magazine_indices mi JOIN games g ON g.id = mi.game_id LEFT JOIN magazine_index_types t ON t.id = mi.magazine_index_type_id WHERE mi.magazine_issue_id = ?1 ORDER BY mi.page IS NULL, mi.page, mi.id")
        .map_err(problem)?;
    let rows = statement.query_map([issue], |r| Ok((r.get::<_, Option<i64>>(0)?.map_or(0, |p| p.max(0) as u32), r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, i64>(2)?, r.get::<_, Option<String>>(3)?.unwrap_or_default()))).map_err(problem)?;
    rows.collect::<Result<_, _>>().map_err(problem)
}

fn recognise(db: &Connection, bytes: &[u8]) -> Answer<Vec<Hit>> {
    use sha2::Digest;
    let sha512 = crate::dev_hash::hex(&sha2::Sha512::digest(bytes));
    let mut statement = db
        .prepare_cached("SELECT DISTINCT r.game_id FROM dumps d JOIN media m ON m.id = d.media_id JOIN game_releases r ON r.id = m.game_release_id WHERE d.sha512 = ?1 AND (d.size IS NULL OR d.size = ?2)")
        .map_err(problem)?;
    let games: Vec<i64> = statement.query_map(params![sha512, bytes.len() as i64], |r| r.get(0)).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)?;
    let mut hits = Vec::new();
    for game in games {
        hits.extend(hit(db, game, Why::Checksum, 1000)?);
    }
    Ok(hits)
}

/// The moment of the last screenshot fetch, so that two are never hurried.
fn wait_your_turn() {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = *last
        && !cfg!(test)
        && at.elapsed() < PAUSE
    {
        std::thread::sleep(PAUSE - at.elapsed());
    }
    *last = Some(std::time::Instant::now());
}

impl crate::catalogue::Source for AtariLegend {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn credit(&self) -> String {
        crate::i18n::tr("Atari Legend (CC BY-NC-SA 4.0)").to_string()
    }

    fn machines(&self) -> &'static [&'static str] {
        &MACHINES
    }

    fn installed(&self) -> bool {
        database_path(&self.folder).is_file()
    }

    fn fetch_or_update(&self, progress: &Progress) -> Answer<()> {
        let (temp, kept) = fetch_and_convert(&self.folder, &self.listing, progress)?;
        // The old database is closed before the new one takes its place.
        let mut held = self.db.lock().unwrap_or_else(|e| e.into_inner());
        *held = None;
        install(&temp, &self.folder, &kept)
    }

    fn check_for_update(&self) -> Answer<Option<String>> {
        check_for_update(&self.folder, &self.listing, now())
    }

    fn about(&self) -> Option<String> {
        kept(&self.folder).version.or_else(|| self.with(|db| Ok(meta(db, "version"))).ok().flatten())
    }

    fn genres(&self) -> Answer<Vec<String>> {
        self.with(|db| {
            let mut statement = db.prepare("SELECT name FROM genres WHERE name IS NOT NULL ORDER BY name").map_err(problem)?;
            statement.query_map([], |r| r.get::<_, String>(0)).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)
        })
    }

    fn search(&self, query: &Query) -> Answer<Vec<Hit>> {
        self.with(|db| search(db, query))
    }

    fn entry(&self, id: i64) -> Answer<Option<Entry>> {
        self.with(|db| entry(db, id))
    }

    fn label(&self, id: i64) -> Answer<Option<Label>> {
        self.with(|db| label(db, id))
    }

    fn recognise(&self, bytes: &[u8], _name: &str) -> Answer<Vec<Hit>> {
        self.with(|db| recognise(db, bytes))
    }

    /// Fetches one screenshot into `screens` in its folder, one at a time with a pause between, and only from the
    /// site's own address for them.
    fn fetch_file(&self, download: &Download, progress: &Progress) -> Answer<PathBuf> {
        let address = download.url.as_deref().ok_or_else(|| crate::i18n::tr("There's nothing to fetch for that.").to_string())?;
        let allowed = (address.starts_with(SITE) && !address.contains("..")) || (cfg!(test) && address.starts_with("file://"));
        if !allowed || download.kind != FileKind::RunningScreen {
            return Err(crate::i18n::tr("Limoniter fetches only Atari Legend's screenshots.").to_string());
        }
        let place = self.folder.join("screens");
        let name: String = download.name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.')).collect();
        // Screenshots are numbered across the whole site, so the number is the name.
        let target = place.join(format!("{}-{name}", download.entry));
        if std::fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Ok(target);
        }
        std::fs::create_dir_all(&place).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", place.display()))?;
        wait_your_turn();
        progress.begin(Stage::Fetching, 0);
        let (reader, _) = crate::zxdb_import::open(address)?;
        let bytes = crate::zxdb_import::read_limited(reader, MOST_SCREENSHOT, progress)?;
        if bytes.is_empty() {
            return Err(crate::i18n::tr("The screenshot was empty.").to_string());
        }
        let partial = target.with_extension("part");
        std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, &target)).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", target.display()))?;
        Ok(target)
    }

    fn magazines(&self) -> Answer<Vec<Magazine>> {
        self.with(magazines)
    }

    fn issues(&self, magazine: i64) -> Answer<Vec<Issue>> {
        self.with(|db| issues(db, magazine))
    }

    fn issue(&self, id: i64) -> Answer<Option<Issue>> {
        self.with(|db| issue(db, id))
    }

    fn find_issue(&self, magazine: &str, number: Option<i32>, year: Option<i32>, month: Option<u32>) -> Answer<Vec<Issue>> {
        self.with(|db| find_issue(db, magazine, number, year, month))
    }

    fn type_ins(&self, id: i64) -> Answer<Vec<TypeIn>> {
        self.with(|db| type_ins(db, id))
    }

    fn recognise_issue(&self, bytes: &[u8]) -> Answer<Option<Issue>> {
        let md5 = crate::dev_hash::hex(&crate::dev_hash::md5(bytes));
        let id: Option<i64> = self.known()?.query_row("SELECT issue_id FROM known_issues WHERE md5 = ?1 AND (size IS NULL OR size = ?2)", params![md5, bytes.len() as i64], |r| r.get(0)).optional().map_err(problem)?;
        match id {
            Some(id) => self.with(|db| issue(db, id)),
            None => Ok(None),
        }
    }

    fn remember_issue(&self, bytes: &[u8], issue: i64) -> Answer<()> {
        let md5 = crate::dev_hash::hex(&crate::dev_hash::md5(bytes));
        self.known()?.execute("INSERT OR REPLACE INTO known_issues (md5, size, issue_id) VALUES (?1, ?2, ?3)", params![md5, bytes.len() as i64, issue]).map_err(problem)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "atari_legend_tests.rs"]
pub(crate) mod tests;

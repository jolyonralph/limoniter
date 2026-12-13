//! ZXDB, the open database of Sinclair software, as a catalogue (`crate::catalogue::Source`): titles and their other
//! titles, authors and publishers, releases, machines (ZX80, ZX81, every Spectrum, the Next, SAM, Timex, Pentagon and
//! more), genres, downloads (tapes, disks, snapshots, screens, inlays, instructions), and every magazine and issue with
//! what they printed on which page: reviews, adverts and programs to type in.
//!
//! ZXDB was made by Einar Saukas from World of Spectrum, SPOT/SPEX, the RZX Archive and ZXSR, and is kept up by him
//! and many others (github.com/zxdb/ZXDB). It's under the Open Database License (ODbL 1.0, in
//! `data/licences/ODbL-1.0.txt`): it's credited wherever its data is shown (`CREDIT`), and Limoniter never ships it.
//! The person fetches it when they ask, and it's converted on their computer (`zxdb_import.rs`) into
//! `zxdb/zxdb.sqlite` in Limoniter's data folder.
//!
//! **Reading it**: `Db::open` on that folder, then plain questions, each answered from the database alone:
//!
//! - `search(query)`: titles, other titles, authors' and publishers' names, with filters (machine, genre, years,
//!   status, type-ins only); best first. Empty words with a filter list what it lets through, best known first.
//! - `entry(id)`: everything about one title, its downloads' web addresses worked out (and whether Limoniter may fetch
//!   each), its magazine references with the address of the page's scan where the magazine's pages are scanned.
//! - `label(id)`: an author's or a publisher's works.
//! - `magazines()`, `issues(magazine)`, `issue(id)`: with each issue's PDF and page scans' addresses, from the
//!   magazine's masks (`expand_mask`); `type_ins(issue)`: the programs printed in it, in page order.
//! - `find_issue(name, number, year, month)`: the issues that best fit what was read off a cover.
//! - `recognise_file(bytes, name)`: what a file is, by the checksum ZXDB records for the zip, then by what Limoniter
//!   fetched before (`known_files`, kept apart in `known-files.sqlite` so a new ZXDB keeps it), then by its name (or
//!   the names in a zip, or a TOSEC-style "Title (1984)(Publisher)" name), then by the names on a tape's headers.
//! - `fetch(download)`: one of an entry's files into `zxdb/files/`, a zip unpacked (only the kinds Limoniter opens);
//!   refused for the programs of an entry whose owner doesn't allow them to be given away, and for anything in
//!   ZXDB's own `/denied/` folder. What's unpacked is remembered in `known_files`.
//! - `picture(path, border)`: a fetched picture to show; a Spectrum `.scr` is drawn with `zx_screen`.
//!
//! **Files ZXDB points to are other people's**: `/pub/…` is World of Spectrum's archive (now a mirror on archive.org),
//! `/nvg/…` the nvg archive's mirror on archive.org, and `/zxdb/…` Spectrum Computing's own; `web_address` turns each
//! into its address.
//!
//! `Zxdb` is the catalogue source, keeping one open `Db` and fetching or updating it.

use crate::catalogue::{self, Availability, Credit, Download, Entry, FileKind, Hit, Issue, Label, LabelRef, Magazine, Note, Progress, Query, Reference, Relation, Release, Remake, Stage, Status, TypeIn, Why};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Its id among the catalogues, and its name.
pub const SOURCE_ID: &str = "zxdb";
pub const NAME: &str = "ZXDB";
/// Its home, for the credit's link.
pub const SITE: &str = "https://github.com/zxdb/ZXDB";
/// The licence it's under, in full.
pub const LICENCE: &str = include_str!("../data/licences/ODbL-1.0.txt");

/// Where the files ZXDB lists are: World of Spectrum's (`/pub/`) and nvg's (`/nvg/`) archives, mirrored on
/// archive.org, and Spectrum Computing's own (`/zxdb/`).
pub const WOS_MIRROR: &str = "https://archive.org/download/World_of_Spectrum_June_2017_Mirror/World%20of%20Spectrum%20June%202017%20Mirror.zip/World%20of%20Spectrum%20June%202017%20Mirror/";
pub const NVG_MIRROR: &str = "https://archive.org/download/mirror-ftp-nvg/Mirror_ftp_nvg.zip/";
pub const ZXDB_FILES: &str = "https://spectrumcomputing.co.uk/zxdb/";

/// How many hits a search gives unless asked for fewer.
pub const MOST_HITS: usize = 200;
/// The most a file fetched may be, and the most each file unpacked from it may be, in bytes.
pub const MOST_FETCH: u64 = 32 << 20;
/// The most taken for a magazine's issue (its PDF), which is far bigger than a program.
pub const MOST_ISSUE: u64 = 512 << 20;
const MOST_UNPACKED: u64 = 64 << 20;
/// The most files taken from one zip.
const MOST_IN_ZIP: usize = 64;

/// The machines ZXDB covers that Limoniter has, by Limoniter's own ids.
pub const MACHINES: [&str; 9] = ["spectrum48", "spectrum128", "spectrum+3", "pentagon", "next", "zx80", "zx81", "jupiterace", "ql"];

/// The endings of the files Limoniter opens that ZXDB's files have: programs (tapes, snapshots, disks, ROMs, ZX80
/// and ZX81 programs), pictures, and documents, pokes and music.
pub(crate) const PROGRAM_ENDINGS: [&str; 18] = ["tap", "tzx", "z80", "sna", "dsk", "trd", "scl", "mdr", "mgt", "sad", "img", "hdf", "nex", "p", "p81", "81", "o", "rom"];
const OTHER_ENDINGS: [&str; 10] = ["scr", "gif", "png", "jpg", "jpeg", "txt", "pdf", "pok", "ay", "mp3"];

type Answer<T> = Result<T, String>;

fn db_problem(e: rusqlite::Error) -> String {
    crate::i18n::tf!("ZXDB couldn't be read: {e}")
}

/// Where ZXDB is kept: `zxdb` in Limoniter's data folder.
pub fn folder() -> Option<PathBuf> {
    crate::settings::data_folder().map(|f| f.join("zxdb"))
}

/// The converted database in a ZXDB folder.
pub fn database_path(folder: &Path) -> PathBuf {
    folder.join("zxdb.sqlite")
}

/// What Limoniter has learnt itself (files it fetched and unpacked, magazines' PDFs the person said were an issue),
/// kept apart from ZXDB so that a newer ZXDB keeps it.
pub fn known_path(folder: &Path) -> PathBuf {
    folder.join("known-files.sqlite")
}

/// Where fetched files are kept.
pub fn files_folder(folder: &Path) -> PathBuf {
    folder.join("files")
}

// ---------- Words and names ----------

/// The words in a text, lower case, accents taken off ("Coupé" is "coupe"): what's searched for and searched in.
pub fn words(text: &str) -> Vec<String> {
    use unicode_normalization::UnicodeNormalization;
    let mut out = Vec::new();
    let mut word = String::new();
    for c in text.nfkd() {
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        } else if !unicode_normalization::char::is_combining_mark(c) && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// A title as one key, for matching titles written differently: its words run together ("Manic Miner" and
/// "MANICMINER" are both "manicminer").
pub fn title_key(text: &str) -> String {
    words(text).concat()
}

/// A file's name as files are looked up by it: in lower case, and a zipped file (`x.tap.zip`) by what's in it
/// (`x.tap`), so a zip and the file in it are known by the same name.
pub fn file_name_key(name: &str) -> String {
    let lower = name.to_lowercase();
    match lower.strip_suffix(".zip") {
        Some(inside) if inside.contains('.') => inside.to_string(),
        _ => lower,
    }
}

/// The machines Limoniter has that a ZXDB machine type is (by ZXDB's numbers for them).
pub fn machines_of(machinetype: Option<i64>) -> Vec<&'static str> {
    match machinetype {
        Some(1..=3) => vec!["spectrum48"],
        Some(4) => vec!["spectrum48", "spectrum128"],
        Some(5..=7 | 10) => vec!["spectrum128"],
        Some(8 | 9) => vec!["spectrum+3"],
        Some(14) => vec!["pentagon"],
        Some(17) => vec!["ql"],
        Some(18) => vec!["zx80"],
        Some(19..=24) => vec!["zx81"],
        Some(27) => vec!["next"],
        Some(28) => vec!["jupiterace"],
        _ => Vec::new(),
    }
}

/// What a ZXDB file type is for (by ZXDB's numbers for them).
pub fn file_kind(filetype: i64) -> FileKind {
    match filetype {
        8 | 21 | 22 => FileKind::Tape,
        10 | 72 => FileKind::Snapshot,
        11 => FileKind::Disk,
        17 | 18 => FileKind::Cartridge,
        19 | 20 => FileKind::Archive,
        1 => FileKind::LoadingScreen,
        2 => FileKind::RunningScreen,
        3 => FileKind::OpeningScreen,
        4..=7 | 45 | 55 | 67 => FileKind::Inlay,
        28 | 29 => FileKind::Instructions,
        31 => FileKind::Map,
        50..=52 => FileKind::Advert,
        23..=27 => FileKind::Music,
        74 => FileKind::Pokes,
        32 | 71 => FileKind::SourceCode,
        0 => FileKind::Link,
        _ => FileKind::Other,
    }
}

/// An entry's availability, from ZXDB's letter for it and its words.
pub fn availability(code: Option<&str>, text: Option<String>) -> Availability {
    let status = match code {
        Some("A" | "R") => Status::Available,
        Some("X") => Status::Elsewhere,
        Some("D" | "S") => Status::Denied,
        Some("N") => Status::NeverReleased,
        Some("?") => Status::Missing,
        Some("T") => Status::NotTypedIn,
        Some("*") => Status::Duplicate,
        _ => Status::Unknown,
    };
    Availability { status, text: text.unwrap_or_default() }
}

/// ZXDB's letters for a status.
fn status_codes(status: Status) -> &'static [&'static str] {
    match status {
        Status::Available => &["A", "R"],
        Status::Elsewhere => &["X"],
        Status::Denied => &["D", "S"],
        Status::NeverReleased => &["N"],
        Status::Missing => &["?"],
        Status::NotTypedIn => &["T"],
        Status::Duplicate => &["*"],
        Status::Unknown => &[],
    }
}

fn ending(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

fn is_program_name(name: &str) -> bool {
    PROGRAM_ENDINGS.contains(&ending(name).as_str())
}

/// Whether Limoniter opens a file by this name.
pub fn known_kind(name: &str) -> bool {
    let ending = ending(name);
    PROGRAM_ENDINGS.contains(&ending.as_str()) || OTHER_ENDINGS.contains(&ending.as_str())
}

/// A name that's safe to save a file under: letters, digits, spaces and `-_.()[]+,` kept, anything else an
/// underscore, no dots or spaces at either end, its ending kept within 100 characters. Never empty, never a path.
pub fn safe_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')' | '[' | ']' | '+' | ',') { c } else { '_' }).collect();
    let clean = clean.trim_matches([' ', '.']).to_string();
    let clean = if clean.chars().count() > 100 {
        let ending = ending(&clean);
        let stem: String = clean.chars().take(90).collect();
        if ending.is_empty() || ending.len() > 8 { stem } else { format!("{}.{ending}", stem.trim_end_matches([' ', '.'])) }
    } else {
        clean
    };
    if clean.is_empty() { "file".to_string() } else { clean }
}

// ---------- Web addresses ----------

/// How long a `{pN}` (where a page's number goes) at the start of a text is, if there's one there.
fn page_placeholder(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("{p")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    rest[digits..].starts_with('}').then_some(digits + 3)
}

/// A path or address with the characters an address can't have escaped; a `{pN}` is left for the page number.
/// An address already escaped (`%20`) keeps its escapes.
fn escape(text: &str, address: bool) -> String {
    let mut out = String::new();
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < bytes.len() {
        if bytes[at] == b'{'
            && let Some(length) = page_placeholder(&text[at..])
        {
            out.push_str(&text[at..at + length]);
            at += length;
            continue;
        }
        let b = bytes[at];
        if b.is_ascii_alphanumeric() || b"-_.~/()!*'+,;=:@$&".contains(&b) || (address && matches!(b, b'%' | b'?' | b'#')) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
        at += 1;
    }
    out
}

/// The web address of a file as ZXDB links it: `/pub/`, `/nvg/` and `/zxdb/` are the archives' mirrors, and an
/// address is itself. None for anything else (`/denied/`, links ZXDB keeps for its own use).
pub fn web_address(link: &str) -> Option<String> {
    for (folder, base) in [("/pub/", WOS_MIRROR), ("/nvg/", NVG_MIRROR), ("/zxdb/", ZXDB_FILES)] {
        if let Some(rest) = link.strip_prefix(folder) {
            return Some(format!("{base}{}", escape(rest, false)));
        }
    }
    (link.starts_with("https://") || link.starts_with("http://")).then(|| escape(link, true))
}

/// A magazine's mask filled in for an issue (and a page), as ZXDB's README sets out: `{iN}` the issue's number,
/// `{vN}` its volume, `{yN}` its year, `{mN}` its month, `{dN}` its day and `{pN}` the page, each with at least N
/// digits (a year with fewer than 4 is its last N); `{MN}` the month's English name in exactly N letters (`{M}` all
/// of it); `{sX}` and `{uX}` the special issue's and the supplement's names after the text X, or nothing when there's
/// none. Without a page, `{pN}` is left in. None when the mask needs something the issue hasn't.
pub fn expand_mask(mask: &str, issue: &Issue, page: Option<u32>) -> Option<String> {
    let mut out = String::new();
    let mut rest = mask;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            rest = &rest[open..];
            break;
        };
        let token = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        let mut chars = token.chars();
        let letter = chars.next();
        let argument = chars.as_str();
        let width: usize = argument.parse().unwrap_or(1);
        let padded = |value: Option<i64>| value.map(|v| format!("{v:0width$}"));
        let piece = match letter {
            Some('i') => padded(issue.number.map(i64::from))?,
            Some('v') => padded(issue.volume.map(i64::from))?,
            Some('m') => padded(issue.month.map(i64::from))?,
            Some('d') => padded(issue.day.map(i64::from))?,
            Some('y') => {
                let year = i64::from(issue.year?);
                if width >= 4 { format!("{year:0width$}") } else { format!("{:0width$}", year.rem_euclid(10i64.pow(width as u32))) }
            }
            Some('M') => {
                let name = catalogue::MONTHS.get(issue.month?.checked_sub(1)? as usize)?;
                if argument.is_empty() { name.to_string() } else { name.chars().take(width).collect() }
            }
            Some('p') => match page {
                Some(page) => format!("{page:0width$}"),
                None => format!("{{{token}}}"),
            },
            Some('s') => issue.special.as_deref().map_or(String::new(), |s| format!("{argument}{s}")),
            Some('u') => issue.supplement.as_deref().map_or(String::new(), |s| format!("{argument}{s}")),
            _ => format!("{{{token}}}"),
        };
        out.push_str(&piece);
    }
    out.push_str(rest);
    Some(out)
}

/// A mask filled in for an issue and made a web address.
pub fn mask_address(mask: &str, issue: &Issue, page: Option<u32>) -> Option<String> {
    expand_mask(mask, issue, page).and_then(|link| web_address(&link))
}

// ---------- The database ----------

/// The columns a download is read from, and the tables they're in.
const DOWNLOAD_COLUMNS: &str = "d.id, d.entry_id, d.release_seq, d.file_link, d.file_size, d.file_md5, d.filetype_id, ft.text, d.scr_border, d.is_demo, mt.text, d.release_year, d.comments";
const DOWNLOAD_TABLES: &str = "downloads d LEFT JOIN filetypes ft ON ft.id = d.filetype_id LEFT JOIN machinetypes mt ON mt.id = d.machinetype_id";

/// What a hit and an entry both start from.
struct Summary {
    title: String,
    machine: Option<String>,
    machinetype: Option<i64>,
    genre: Option<String>,
    availability: Availability,
    players: Option<u32>,
    language: Option<String>,
    year: Option<i32>,
    publisher: Option<String>,
    votes: i64,
}

const SUMMARY_SQL: &str = "SELECT e.title, mt.text, e.machinetype_id, g.text, e.availabletype_id, a.text, e.max_players, lg.text,
    (SELECT r.release_year FROM releases r WHERE r.entry_id = e.id AND r.release_year IS NOT NULL ORDER BY r.release_seq LIMIT 1),
    (SELECT l.name FROM publishers p JOIN labels l ON l.id = p.label_id WHERE p.entry_id = e.id ORDER BY p.release_seq, p.publisher_seq LIMIT 1),
    (SELECT COALESCE(SUM(s.votes), 0) FROM scores s WHERE s.entry_id = e.id)
    FROM entries e
    LEFT JOIN machinetypes mt ON mt.id = e.machinetype_id
    LEFT JOIN genretypes g ON g.id = e.genretype_id
    LEFT JOIN availabletypes a ON a.id = e.availabletype_id
    LEFT JOIN languages lg ON lg.id = e.language_id
    WHERE e.id = ?1";

/// The columns an issue is read from (with its magazine's masks where it hasn't its own).
const ISSUE_SQL: &str = "SELECT i.id, i.magazine_id, mg.name, i.number, i.volume, i.date_year, i.date_month, i.date_day, i.special, i.supplement, i.cover_page,
    COALESCE(i.link_mask, mg.link_mask), COALESCE(i.archive_mask, mg.archive_mask), COALESCE(i.translation_mask, mg.translation_mask)
    FROM issues i JOIN magazines mg ON mg.id = i.magazine_id";

/// The order issues came out in.
const ISSUE_ORDER: &str = "ORDER BY i.date_year IS NULL, i.date_year, i.date_month, i.date_day, i.volume, i.number, i.id";

/// ZXDB, open for reading, with Limoniter's own known files beside it.
pub struct Db {
    db: Connection,
    known: Connection,
    folder: PathBuf,
    /// Whether searching is FTS5's (else the plain table's LIKE).
    fts: bool,
}

/// What's known about the ZXDB here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub version: Option<String>,
    pub committed: Option<String>,
    pub made: Option<String>,
    pub entries: u64,
}

impl Db {
    /// Opens the ZXDB in a folder.
    pub fn open(folder: &Path) -> Answer<Db> {
        let path = database_path(folder);
        if !path.is_file() {
            return Err(crate::i18n::tr("ZXDB hasn't been fetched yet.").to_string());
        }
        let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(db_problem)?;
        let meta = |key: &str| db.query_row("SELECT value FROM lim_meta WHERE key = ?1", [key], |r| r.get::<_, Option<String>>(0)).ok().flatten();
        if meta("format").as_deref() != Some(crate::zxdb_import::FORMAT) {
            return Err(crate::i18n::tr("This copy of ZXDB was converted differently; please fetch it again.").to_string());
        }
        let fts = meta("search").as_deref() == Some("fts5");
        let known = Connection::open(known_path(folder)).map_err(db_problem)?;
        let _ = known.busy_timeout(std::time::Duration::from_secs(2));
        known
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS known_files (md5 TEXT NOT NULL, size INTEGER, entry_id INTEGER NOT NULL, download_id INTEGER, name TEXT, PRIMARY KEY (md5, entry_id));
                 CREATE TABLE IF NOT EXISTS known_issues (md5 TEXT PRIMARY KEY, size INTEGER, issue_id INTEGER NOT NULL);",
            )
            .map_err(db_problem)?;
        Ok(Db { db, known, folder: folder.to_path_buf(), fts })
    }

    /// Its version, dates and size.
    pub fn about(&self) -> About {
        let meta = |key: &str| self.db.query_row("SELECT value FROM lim_meta WHERE key = ?1", [key], |r| r.get::<_, Option<String>>(0)).ok().flatten();
        let entries = self.db.query_row("SELECT COUNT(*) FROM entries", [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        About { version: meta("version"), committed: meta("committed"), made: meta("made"), entries: entries.max(0) as u64 }
    }

    /// Every genre, in order, for a filter's list.
    pub fn genres(&self) -> Answer<Vec<String>> {
        let mut statement = self.db.prepare_cached("SELECT text FROM genretypes ORDER BY text").map_err(db_problem)?;
        statement.query_map([], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)
    }

    fn summary(&self, id: i64) -> Answer<Option<Summary>> {
        let mut statement = self.db.prepare_cached(SUMMARY_SQL).map_err(db_problem)?;
        statement
            .query_row([id], |r| {
                Ok(Summary {
                    title: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    machine: r.get(1)?,
                    machinetype: r.get(2)?,
                    genre: r.get(3)?,
                    availability: availability(r.get::<_, Option<String>>(4)?.as_deref(), r.get(5)?),
                    players: r.get::<_, Option<i64>>(6)?.map(|p| p.max(0) as u32),
                    language: r.get(7)?,
                    year: r.get::<_, Option<i64>>(8)?.map(|y| y as i32),
                    publisher: r.get(9)?,
                    votes: r.get::<_, Option<i64>>(10)?.unwrap_or(0),
                })
            })
            .optional()
            .map_err(db_problem)
    }

    /// A download as a catalogue's, with its address and whether it may be fetched.
    fn download_of(r: &Row<'_>, owner: &Availability) -> rusqlite::Result<Download> {
        let link: String = r.get::<_, Option<String>>(3)?.unwrap_or_default();
        let filetype: i64 = r.get::<_, Option<i64>>(6)?.unwrap_or(99);
        let kind = file_kind(filetype);
        let name = link.rsplit('/').next().unwrap_or("").to_string();
        let url = web_address(&link);
        let refused = refusal(&link, &name, kind, url.is_some(), owner);
        Ok(Download {
            id: r.get(0)?,
            entry: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
            release: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            fetchable: refused.is_none(),
            refused,
            url,
            name,
            link,
            size: r.get::<_, Option<i64>>(4)?.map(|s| s.max(0) as u64),
            md5: r.get::<_, Option<String>>(5)?.map(|m| m.to_ascii_lowercase()).filter(|m| !m.is_empty()),
            kind,
            kind_text: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
            border: if kind.is_picture() { r.get::<_, Option<i64>>(8)?.map(|b| (b & 7) as u8) } else { None },
            demo: r.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0,
            machine: r.get(10)?,
            year: r.get::<_, Option<i64>>(11)?.map(|y| y as i32),
            comments: r.get(12)?,
        })
    }

    /// The picture to show beside a hit: its running screen, else its loading screen.
    fn screen_of(&self, id: i64, owner: &Availability) -> Answer<Option<Download>> {
        let sql = format!("SELECT {DOWNLOAD_COLUMNS} FROM {DOWNLOAD_TABLES} WHERE d.entry_id = ?1 AND d.filetype_id IN (1, 2) ORDER BY d.filetype_id DESC, d.release_seq, d.id LIMIT 1");
        let mut statement = self.db.prepare_cached(&sql).map_err(db_problem)?;
        statement.query_row([id], |r| Self::download_of(r, owner)).optional().map_err(db_problem)
    }

    /// One entry as a hit, with how it was found and its score (its popularity added).
    fn hit(&self, id: i64, why: Why, score: i64) -> Answer<Option<Hit>> {
        let Some(summary) = self.summary(id)? else { return Ok(None) };
        let screen = self.screen_of(id, &summary.availability)?;
        Ok(Some(Hit {
            source: SOURCE_ID,
            id,
            title: summary.title,
            year: summary.year,
            publisher: summary.publisher,
            machines: machines_of(summary.machinetype),
            machine: summary.machine,
            genre: summary.genre,
            availability: summary.availability,
            screen,
            why,
            score: score + popularity(summary.votes),
        }))
    }

    /// Several entries as hits, each once, the best known first.
    fn hits(&self, found: impl IntoIterator<Item = (i64, Why)>) -> Answer<Vec<Hit>> {
        let mut seen = HashSet::new();
        let mut hits = Vec::new();
        for (id, why) in found {
            if seen.insert(id)
                && let Some(hit) = self.hit(id, why, 0)?
            {
                hits.push(hit);
            }
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.id.cmp(&b.id)));
        Ok(hits)
    }

    fn is_type_in(&self, id: i64) -> Answer<bool> {
        let mut statement = self
            .db
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM magrefs m JOIN referencetypes r ON r.id = m.referencetype_id WHERE m.entry_id = ?1 AND r.text = 'Type-in') OR EXISTS (SELECT 1 FROM booktypeins b WHERE b.entry_id = ?1)")
            .map_err(db_problem)?;
        statement.query_row([id], |r| r.get(0)).map_err(db_problem)
    }

    fn passes(&self, hit: &Hit, query: &Query) -> Answer<bool> {
        if let Some(machine) = &query.machine
            && !hit.machines.contains(&machine.as_str())
        {
            return Ok(false);
        }
        if let Some(genre) = &query.genre
            && !hit.genre.as_deref().is_some_and(|g| g.to_lowercase().starts_with(&genre.to_lowercase()))
        {
            return Ok(false);
        }
        if let Some((from, to)) = query.years
            && !hit.year.is_some_and(|y| (from..=to).contains(&y))
        {
            return Ok(false);
        }
        if !query.status.is_empty() && !query.status.contains(&hit.availability.status) {
            return Ok(false);
        }
        if query.type_ins_only && !self.is_type_in(hit.id)? {
            return Ok(false);
        }
        Ok(true)
    }

    /// What the search index has for some words (each a word's start): its kind (`e` an entry's title, `a` another
    /// title, `l` a person's or company's name, `m` a magazine's name), the number it's for, and its text.
    fn matches(&self, words: &[String]) -> Answer<Vec<(String, i64, String)>> {
        let read = |r: &Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?));
        if self.fts {
            let wanted = words.iter().map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ");
            let mut statement = self.db.prepare_cached("SELECT kind, ref, text FROM lim_search WHERE lim_search MATCH ?1 ORDER BY rank LIMIT 5000").map_err(db_problem)?;
            return statement.query_map([wanted], read).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem);
        }
        let conditions = (1..=words.len()).map(|n| format!("words LIKE ?{n}")).collect::<Vec<_>>().join(" AND ");
        let mut statement = self.db.prepare(&format!("SELECT kind, ref, text FROM lim_search WHERE {conditions} LIMIT 5000")).map_err(db_problem)?;
        let patterns: Vec<String> = words.iter().map(|w| format!("% {w}%")).collect();
        statement.query_map(rusqlite::params_from_iter(patterns.iter()), read).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)
    }

    /// Searches titles, other titles and authors' and publishers' names, then the filters; best first.
    pub fn search(&self, query: &Query) -> Answer<Vec<Hit>> {
        let most = if query.most == 0 { MOST_HITS } else { query.most.min(5000) };
        let wanted = words(&query.text);
        if wanted.is_empty() {
            return self.browse(query, most);
        }
        let whole = wanted.concat();
        // Each entry's best score so far, and why.
        let mut found: HashMap<i64, (i64, Why)> = HashMap::new();
        let mut add = |id: i64, score: i64, why: Why| {
            let best = found.entry(id).or_insert((i64::MIN, Why::Title));
            if score > best.0 {
                *best = (score, why);
            }
        };
        let mut labels = 0;
        for (kind, id, text) in self.matches(&wanted)? {
            let key = title_key(&text);
            let closeness = if key == whole { 2 } else { usize::from(key.starts_with(&whole)) };
            match kind.as_str() {
                "e" => add(id, [400, 700, 1000][closeness], Why::Title),
                "a" => add(id, [300, 500, 800][closeness], Why::Alias(text)),
                "l" if labels < 40 => {
                    labels += 1;
                    let exact = if closeness == 2 { 150 } else { 0 };
                    for work in self.works_of(id)? {
                        match work {
                            (entry, true) => add(entry, 250 + exact, Why::Author(text.clone())),
                            (entry, false) => add(entry, 200 + exact, Why::Publisher(text.clone())),
                        }
                    }
                }
                _ => {}
            }
        }
        let mut candidates: Vec<(i64, (i64, Why))> = found.into_iter().collect();
        candidates.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
        candidates.truncate(3000);
        let mut hits = Vec::new();
        for (id, (score, why)) in candidates {
            if let Some(hit) = self.hit(id, why, score)?
                && self.passes(&hit, query)?
            {
                hits.push(hit);
            }
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)).then(a.id.cmp(&b.id)));
        hits.truncate(most);
        Ok(hits)
    }

    /// A label's works: each entry, and whether as its author (else its publisher).
    fn works_of(&self, label: i64) -> Answer<Vec<(i64, bool)>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT entry_id, 1 FROM authors WHERE label_id = ?1 OR team_id = ?1 UNION SELECT entry_id, 0 FROM publishers WHERE label_id = ?1")
            .map_err(db_problem)?;
        statement.query_map([label], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0))).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)
    }

    /// With no words: whatever the filters let through, the best known first. Nothing without a filter.
    fn browse(&self, query: &Query, most: usize) -> Answer<Vec<Hit>> {
        let mut conditions = Vec::new();
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(machine) = &query.machine {
            let types: Vec<String> = (0..64).filter(|t| machines_of(Some(*t)).contains(&machine.as_str())).map(|t| t.to_string()).collect();
            conditions.push(format!("e.machinetype_id IN ({})", if types.is_empty() { "NULL".to_string() } else { types.join(", ") }));
        }
        if let Some(genre) = &query.genre {
            values.push(format!("{}%", genre.replace(['%', '_'], "")).into());
            conditions.push(format!("e.genretype_id IN (SELECT id FROM genretypes WHERE text LIKE ?{})", values.len()));
        }
        if let Some((from, to)) = query.years {
            values.push(i64::from(from).into());
            values.push(i64::from(to).into());
            conditions.push(format!(
                "(SELECT r.release_year FROM releases r WHERE r.entry_id = e.id AND r.release_year IS NOT NULL ORDER BY r.release_seq LIMIT 1) BETWEEN ?{} AND ?{}",
                values.len() - 1,
                values.len()
            ));
        }
        if !query.status.is_empty() {
            let mut either = Vec::new();
            let codes: Vec<String> = query.status.iter().flat_map(|s| status_codes(*s)).map(|c| format!("'{c}'")).collect();
            if !codes.is_empty() {
                either.push(format!("e.availabletype_id IN ({})", codes.join(", ")));
            }
            if query.status.contains(&Status::Unknown) {
                either.push("e.availabletype_id IS NULL".to_string());
            }
            conditions.push(format!("({})", either.join(" OR ")));
        }
        if query.type_ins_only {
            conditions.push("(EXISTS (SELECT 1 FROM magrefs m JOIN referencetypes rt ON rt.id = m.referencetype_id WHERE m.entry_id = e.id AND rt.text = 'Type-in') OR EXISTS (SELECT 1 FROM booktypeins b WHERE b.entry_id = e.id))".to_string());
        }
        if conditions.is_empty() {
            return Ok(Vec::new());
        }
        values.push((most as i64).into());
        let sql = format!(
            "SELECT e.id FROM entries e WHERE {} ORDER BY (SELECT COALESCE(SUM(s.votes), 0) FROM scores s WHERE s.entry_id = e.id) DESC, e.title, e.id LIMIT ?{}",
            conditions.join(" AND "),
            values.len()
        );
        let mut statement = self.db.prepare(&sql).map_err(db_problem)?;
        let ids: Vec<i64> = statement.query_map(rusqlite::params_from_iter(values.iter()), |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        let mut hits = Vec::new();
        for id in ids {
            if let Some(hit) = self.hit(id, Why::Listed, 0)? {
                hits.push(hit);
            }
        }
        Ok(hits)
    }

    /// Every row a query about one thing (an entry, by its number) gives, read by `read`.
    fn rows<T>(&self, sql: &str, key: i64, read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>) -> Answer<Vec<T>> {
        let mut statement = self.db.prepare_cached(sql).map_err(db_problem)?;
        statement.query_map([key], read).map_err(db_problem)?.collect::<Result<Vec<_>, _>>().map_err(db_problem)
    }

    /// Everything about one entry, or None if ZXDB hasn't it.
    pub fn entry(&self, id: i64) -> Answer<Option<Entry>> {
        let Some(summary) = self.summary(id)? else { return Ok(None) };
        let owner = summary.availability.clone();
        let mut authors = Vec::new();
        let mut roles = self.db.prepare_cached("SELECT rt.text FROM roles r JOIN roletypes rt ON rt.id = r.roletype_id WHERE r.entry_id = ?1 AND r.label_id = ?2 ORDER BY rt.text").map_err(db_problem)?;
        let credited = self.rows("SELECT a.label_id, l.name, a.team_id, t.name FROM authors a JOIN labels l ON l.id = a.label_id LEFT JOIN labels t ON t.id = a.team_id WHERE a.entry_id = ?1 ORDER BY a.author_seq", id, |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?))
        })?;
        for (label_id, name, team_id, team_name) in credited {
            let what: Vec<String> = roles.query_map(params![id, label_id], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
            authors.push(Credit { label: LabelRef { id: label_id, name }, team: team_id.map(|t| LabelRef { id: t, name: team_name.unwrap_or_default() }), roles: what });
        }
        drop(roles);
        let mut releases = Vec::new();
        let mut publishers = self.db.prepare_cached("SELECT p.label_id, l.name FROM publishers p JOIN labels l ON l.id = p.label_id WHERE p.entry_id = ?1 AND p.release_seq = ?2 ORDER BY p.publisher_seq").map_err(db_problem)?;
        let released = self.rows(
            "SELECT r.release_seq, r.release_year, r.release_month, r.release_day, r.release_price, r.budget_price, c.symbol, c.prefix, r.currency_id
             FROM releases r LEFT JOIN currencies c ON c.id = r.currency_id WHERE r.entry_id = ?1 ORDER BY r.release_seq",
            id,
            |r| {
                let amount = r.get::<_, Option<f64>>(4)?.or(r.get::<_, Option<f64>>(5)?);
                let price = amount.map(|a| {
                    let symbol = r.get::<_, Option<String>>(6).ok().flatten();
                    let before = r.get::<_, Option<i64>>(7).ok().flatten().unwrap_or(1) != 0;
                    let code = r.get::<_, Option<String>>(8).ok().flatten().unwrap_or_default();
                    match symbol {
                        Some(s) if before => format!("{s}{a:.2}"),
                        Some(s) => format!("{a:.2} {s}"),
                        None => format!("{a:.2} {code}").trim().to_string(),
                    }
                });
                Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<i64>>(3)?, price))
            },
        )?;
        for (number, year, month, day, price) in released {
            let by: Vec<LabelRef> = publishers.query_map(params![id, number], |r| Ok(LabelRef { id: r.get(0)?, name: r.get(1)? })).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
            releases.push(Release { number, year: year.map(|y| y as i32), month: month.map(|m| m as u32), day: day.map(|d| d as u32), publishers: by, price });
        }
        drop(publishers);
        let mut aliases: Vec<String> = Vec::new();
        for alias in self.rows("SELECT title FROM aliases WHERE entry_id = ?1 ORDER BY release_seq, title", id, |r| r.get::<_, String>(0))? {
            if !aliases.contains(&alias) && alias != summary.title {
                aliases.push(alias);
            }
        }
        let downloads = self.rows(&format!("SELECT {DOWNLOAD_COLUMNS} FROM {DOWNLOAD_TABLES} WHERE d.entry_id = ?1 ORDER BY d.release_seq, d.id"), id, |r| Self::download_of(r, &owner))?;
        let references = self.references(id)?;
        let mut relations = self.rows(
            "SELECT r.original_id, e.title, rt.text FROM relations r JOIN entries e ON e.id = r.original_id JOIN relationtypes rt ON rt.id = r.relationtype_id WHERE r.entry_id = ?1 ORDER BY rt.text, e.title",
            id,
            |r| Ok(Relation { entry: r.get(0)?, title: r.get(1)?, kind: r.get(2)? }),
        )?;
        relations.extend(self.rows(
            "SELECT r.entry_id, e.title, rt.reciprocal FROM relations r JOIN entries e ON e.id = r.entry_id JOIN relationtypes rt ON rt.id = r.relationtype_id WHERE r.original_id = ?1 ORDER BY rt.reciprocal, e.title",
            id,
            |r| Ok(Relation { entry: r.get(0)?, title: r.get(1)?, kind: r.get(2)? }),
        )?);
        let remakes = self.rows("SELECT title, file_link, authors, platforms, remake_years FROM remakes WHERE entry_id = ?1 ORDER BY id", id, |r| {
            Ok(Remake { title: r.get(0)?, url: r.get::<_, Option<String>>(1)?.and_then(|l| web_address(&l)), authors: r.get(2)?, platforms: r.get(3)?, years: r.get(4)? })
        })?;
        let notes = self.rows("SELECT nt.text, n.text FROM notes n JOIN notetypes nt ON nt.id = n.notetype_id WHERE n.entry_id = ?1 ORDER BY n.id", id, |r| Ok(Note { kind: r.get(0)?, text: r.get(1)? }))?;
        Ok(Some(Entry {
            source: SOURCE_ID,
            id,
            title: summary.title,
            machines: machines_of(summary.machinetype),
            machine: summary.machine,
            year: summary.year,
            genre: summary.genre,
            players: summary.players,
            language: summary.language,
            availability: summary.availability,
            authors,
            releases,
            aliases,
            downloads,
            references,
            relations,
            remakes,
            notes,
        }))
    }

    /// Where magazines mentioned an entry, by date.
    fn references(&self, id: i64) -> Answer<Vec<Reference>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT rt.text, m.issue_id, m.page, m.is_original FROM magrefs m JOIN referencetypes rt ON rt.id = m.referencetype_id WHERE m.entry_id = ?1 ORDER BY m.issue_id, m.page, m.id")
            .map_err(db_problem)?;
        let rows: Vec<(String, i64, i64, i64)> = statement.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<i64>>(2)?.unwrap_or(0), r.get::<_, Option<i64>>(3)?.unwrap_or(0)))).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        let mut issues: HashMap<i64, Option<Issue>> = HashMap::new();
        let mut references = Vec::new();
        for (kind, issue_id, page, original) in rows {
            if let std::collections::hash_map::Entry::Vacant(place) = issues.entry(issue_id) {
                place.insert(self.issue_with(issue_id, false)?);
            }
            let Some(issue) = issues[&issue_id].as_ref() else { continue };
            let page = page.max(0) as u32;
            references.push(Reference {
                type_in: kind == "Type-in",
                kind,
                magazine_id: issue.magazine_id,
                magazine: issue.magazine.clone(),
                issue_id,
                issue: issue.name(),
                year: issue.year,
                month: issue.month,
                page,
                page_url: if page > 0 { issue.page_scan(page) } else { None },
                issue_pdf: issue.pdf.clone(),
                original: original != 0,
            });
        }
        references.sort_by(|a, b| (a.year.is_none(), a.year, a.month, &a.magazine, a.page).cmp(&(b.year.is_none(), b.year, b.month, &b.magazine, b.page)));
        Ok(references)
    }

    /// An author's or a publisher's works, by year.
    pub fn label(&self, id: i64) -> Answer<Option<Label>> {
        let mut statement = self.db.prepare_cached("SELECT l.name, lt.text, l.country_id, l.link_wikipedia, l.link_site FROM labels l LEFT JOIN labeltypes lt ON lt.id = l.labeltype_id WHERE l.id = ?1").map_err(db_problem)?;
        let Some((name, kind, country, wikipedia, site)) = statement
            .query_row([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?)))
            .optional()
            .map_err(db_problem)?
        else {
            return Ok(None);
        };
        let mut works: Vec<Hit> = Vec::new();
        for (entry, as_author) in self.works_of(id)? {
            let why = if as_author { Why::Author(name.clone()) } else { Why::Publisher(name.clone()) };
            match works.iter_mut().find(|w| w.id == entry) {
                // Both author and publisher: the authorship's the more telling.
                Some(found) if as_author => found.why = why,
                Some(_) => {}
                None => works.extend(self.hit(entry, why, 0)?),
            }
        }
        works.sort_by_key(|w| (w.year.is_none(), w.year, w.title.to_lowercase()));
        Ok(Some(Label { source: SOURCE_ID, id, name, kind, country, wikipedia, site, works }))
    }

    /// Every magazine, by name.
    pub fn magazines(&self) -> Answer<Vec<Magazine>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT mg.id, mg.name, mg.country_id, mg.language_id, mt.text, mg.link_site, (SELECT COUNT(*) FROM issues i WHERE i.magazine_id = mg.id) FROM magazines mg LEFT JOIN magtypes mt ON mt.id = mg.magtype_id ORDER BY mg.name COLLATE NOCASE")
            .map_err(db_problem)?;
        statement
            .query_map([], |r| Ok(Magazine { source: SOURCE_ID, id: r.get(0)?, name: r.get(1)?, country: r.get(2)?, language: r.get(3)?, kind: r.get(4)?, site: r.get(5)?, issues: r.get::<_, i64>(6)?.max(0) as u32 }))
            .map_err(db_problem)?
            .collect::<Result<_, _>>()
            .map_err(db_problem)
    }

    /// An issue from its row: its masks filled in.
    fn issue_of(r: &Row<'_>) -> rusqlite::Result<(Issue, [Option<String>; 3])> {
        let issue = Issue {
            source: SOURCE_ID,
            id: r.get(0)?,
            magazine_id: r.get(1)?,
            magazine: r.get(2)?,
            number: r.get::<_, Option<i64>>(3)?.map(|n| n as i32),
            volume: r.get::<_, Option<i64>>(4)?.map(|n| n as i32),
            year: r.get::<_, Option<i64>>(5)?.map(|n| n as i32),
            month: r.get::<_, Option<i64>>(6)?.map(|n| n as u32),
            day: r.get::<_, Option<i64>>(7)?.map(|n| n as u32),
            special: r.get(8)?,
            supplement: r.get(9)?,
            cover_page: r.get::<_, Option<i64>>(10)?.unwrap_or(1).max(0) as u32,
            pdf: None,
            translation: None,
            page_pattern: None,
            files: Vec::new(),
        };
        Ok((issue, [r.get(11)?, r.get(12)?, r.get(13)?]))
    }

    /// Fills in an issue's addresses from its masks: the page scans' pattern (or the whole issue, when the pages
    /// mask is one PDF), the PDF on archive.org, and its translation.
    fn with_addresses(mut issue: Issue, [link, archive, translation]: [Option<String>; 3]) -> Issue {
        let is_pdf = |a: &String| a.to_ascii_lowercase().ends_with(".pdf");
        let link = link.and_then(|m| mask_address(&m, &issue, None));
        let archive = archive.and_then(|m| mask_address(&m, &issue, None)).filter(is_pdf);
        let mut link_pdf = None;
        match link {
            Some(link) if page_placeholder_in(&link) => issue.page_pattern = Some(link),
            Some(link) if is_pdf(&link) => link_pdf = Some(link),
            _ => {}
        }
        issue.pdf = archive.or(link_pdf);
        issue.translation = translation.and_then(|m| mask_address(&m, &issue, None)).filter(is_pdf);
        issue
    }

    /// One issue, with its other files or not.
    fn issue_with(&self, id: i64, files: bool) -> Answer<Option<Issue>> {
        let mut statement = self.db.prepare_cached(&format!("{ISSUE_SQL} WHERE i.id = ?1")).map_err(db_problem)?;
        let Some((issue, masks)) = statement.query_row([id], Self::issue_of).optional().map_err(db_problem)? else { return Ok(None) };
        let mut issue = Self::with_addresses(issue, masks);
        if files {
            issue.files = self.issue_files(id)?;
        }
        Ok(Some(issue))
    }

    /// The files ZXDB has for an issue (its cover, its contents, an electronic magazine's files), as downloads of
    /// entry 0.
    fn issue_files(&self, id: i64) -> Answer<Vec<Download>> {
        let mut statement = self.db.prepare_cached("SELECT f.id, 0, 0, f.file_link, f.file_size, f.file_md5, f.filetype_id, ft.text, 7, 0, NULL, NULL, f.comments FROM files f LEFT JOIN filetypes ft ON ft.id = f.filetype_id WHERE f.issue_id = ?1 ORDER BY f.id").map_err(db_problem)?;
        let open = Availability { status: Status::Available, text: String::new() };
        statement.query_map([id], |r| Self::download_of(r, &open)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)
    }

    /// A magazine's issues, in the order they came out.
    pub fn issues(&self, magazine: i64) -> Answer<Vec<Issue>> {
        let mut statement = self.db.prepare_cached(&format!("{ISSUE_SQL} WHERE i.magazine_id = ?1 {ISSUE_ORDER}")).map_err(db_problem)?;
        let rows: Vec<(Issue, [Option<String>; 3])> = statement.query_map([magazine], Self::issue_of).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        let mut issues = Vec::new();
        for (issue, masks) in rows {
            let mut issue = Self::with_addresses(issue, masks);
            issue.files = self.issue_files(issue.id)?;
            issues.push(issue);
        }
        Ok(issues)
    }

    /// One issue, with its addresses and files.
    pub fn issue(&self, id: i64) -> Answer<Option<Issue>> {
        self.issue_with(id, true)
    }

    /// The programs an issue printed to be typed in, in page order, each with everything about it.
    pub fn type_ins(&self, issue: i64) -> Answer<Vec<TypeIn>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT m.page, rt.text, m.entry_id FROM magrefs m JOIN referencetypes rt ON rt.id = m.referencetype_id WHERE m.issue_id = ?1 AND m.entry_id IS NOT NULL AND rt.text = 'Type-in' ORDER BY m.page, m.id")
            .map_err(db_problem)?;
        let rows: Vec<(i64, String, i64)> = statement.query_map([issue], |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get(1)?, r.get(2)?))).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        let mut found = Vec::new();
        for (page, kind, entry) in rows {
            if let Some(entry) = self.entry(entry)? {
                found.push(TypeIn { page: page.max(0) as u32, kind, entry });
            }
        }
        Ok(found)
    }

    /// The issues that best fit a magazine's name as read (perhaps a little wrongly) off a cover, and its number,
    /// year and month when they were read too; best first, at most ten.
    pub fn find_issue(&self, magazine: &str, number: Option<i32>, year: Option<i32>, month: Option<u32>) -> Answer<Vec<Issue>> {
        let wanted = magazine_key(magazine);
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut magazines: Vec<(f64, Magazine)> = self.magazines()?.into_iter().map(|m| (likeness(&wanted, &magazine_key(&m.name)), m)).filter(|(l, _)| *l >= 0.5).collect();
        magazines.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        magazines.truncate(3);
        let mut found: Vec<(f64, Issue)> = Vec::new();
        for (likeness, magazine) in magazines {
            for issue in self.issues(magazine.id)? {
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

    // ---------- Recognising files ----------

    /// What a file is, the surest way first: ZXDB's own checksum and size for it; a file Limoniter fetched and
    /// unpacked before (or one inside it, for a zip); its name (or the names inside a zip), as ZXDB names its files,
    /// or a title in a TOSEC-style name; the names on a tape's headers. Only the surest way that finds anything is
    /// used; each hit says which it was (`Hit::why`).
    pub fn recognise_file(&self, bytes: &[u8], name: &str) -> Answer<Vec<Hit>> {
        let md5 = crate::dev_hash::hex(&crate::dev_hash::md5(bytes));
        let mut statement = self.db.prepare_cached("SELECT entry_id FROM downloads WHERE file_md5 = ?1 AND (file_size IS NULL OR file_size = ?2)").map_err(db_problem)?;
        let ids: Vec<i64> = statement.query_map(params![md5, bytes.len() as i64], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        if !ids.is_empty() {
            return self.hits(ids.into_iter().map(|id| (id, Why::Checksum)));
        }
        let inside = files_in_zip(bytes);
        let mut known = Vec::new();
        for file in std::iter::once(bytes).chain(inside.iter().map(|(_, b)| b.as_slice())) {
            known.extend(self.known_entries(&crate::dev_hash::hex(&crate::dev_hash::md5(file)))?);
        }
        if !known.is_empty() {
            return self.hits(known.into_iter().map(|id| (id, Why::KnownFile)));
        }
        let own_name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let mut by_name = Vec::new();
        for file_name in std::iter::once(own_name).chain(inside.iter().map(|(n, _)| n.as_str())) {
            by_name.extend(self.named(file_name)?.into_iter().map(|id| (id, Why::FileName(file_name.to_string()))));
        }
        if by_name.is_empty() {
            by_name.extend(self.tosec_title(own_name)?.into_iter().map(|id| (id, Why::FileName(own_name.to_string()))));
        }
        if !by_name.is_empty() {
            return self.hits(by_name);
        }
        let mut by_tape = Vec::new();
        for (file_name, file) in std::iter::once((own_name, bytes)).chain(inside.iter().map(|(n, b)| (n.as_str(), b.as_slice()))) {
            for header in tape_names(file_name, file) {
                by_tape.extend(self.titled(&header)?.into_iter().map(|id| (id, Why::TapeName(header.clone()))));
            }
        }
        let mut hits = self.hits(by_tape)?;
        hits.truncate(10);
        Ok(hits)
    }

    fn known_entries(&self, md5: &str) -> Answer<Vec<i64>> {
        let mut statement = self.known.prepare_cached("SELECT entry_id FROM known_files WHERE md5 = ?1").map_err(db_problem)?;
        statement.query_map([md5], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)
    }

    /// The entries with a file of this name (or this name zipped, or what this zip has in it).
    fn named(&self, name: &str) -> Answer<Vec<i64>> {
        let key = file_name_key(name);
        if key.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self.db.prepare_cached("SELECT DISTINCT d.entry_id FROM lim_names n JOIN downloads d ON d.id = n.download_id WHERE n.name = ?1").map_err(db_problem)?;
        statement.query_map([key], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)
    }

    /// The entries with a title (or another title) that's this one, written any way.
    fn titled(&self, title: &str) -> Answer<Vec<i64>> {
        let key = title_key(title);
        if key.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self.db.prepare_cached("SELECT DISTINCT entry_id FROM lim_titles WHERE key = ?1").map_err(db_problem)?;
        let mut ids: Vec<i64> = statement.query_map([&key], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        // A tape header's name has ten characters at most, so a longer title is cut short there.
        if ids.is_empty() && title.chars().count() == 10 && key.len() >= 6 {
            let mut statement = self.db.prepare_cached("SELECT DISTINCT entry_id FROM lim_titles WHERE key > ?1 AND key < ?2 LIMIT 20").map_err(db_problem)?;
            ids = statement.query_map(params![key, format!("{key}\u{10FFFF}")], |r| r.get(0)).map_err(db_problem)?.collect::<Result<_, _>>().map_err(db_problem)?;
        }
        Ok(ids)
    }

    /// The entries a TOSEC-style name is ("Manic Miner (1983)(Bug-Byte)[a].tzx": the title, then the year in
    /// brackets), those of that year first when the year's known.
    fn tosec_title(&self, name: &str) -> Answer<Vec<i64>> {
        let Some((title, rest)) = name.split_once(" (") else { return Ok(Vec::new()) };
        let year: Option<i32> = rest.get(..4).and_then(|y| y.parse().ok());
        let mut ids = self.titled(title)?;
        if let Some(year) = year {
            let mut of_year = Vec::new();
            for id in &ids {
                if self.summary(*id)?.is_some_and(|s| s.year == Some(year)) {
                    of_year.push(*id);
                }
            }
            if !of_year.is_empty() {
                ids = of_year;
            }
        }
        Ok(ids)
    }

    /// Remembers a file Limoniter fetched (or unpacked) for an entry, so it's known by its checksum from now on.
    pub fn remember_file(&self, bytes: &[u8], entry: i64, download: Option<i64>, name: &str) -> Answer<()> {
        let md5 = crate::dev_hash::hex(&crate::dev_hash::md5(bytes));
        self.known
            .execute("INSERT OR REPLACE INTO known_files (md5, size, entry_id, download_id, name) VALUES (?1, ?2, ?3, ?4, ?5)", params![md5, bytes.len() as i64, entry, download, name])
            .map_err(db_problem)?;
        Ok(())
    }

    /// Remembers that a file (a magazine's PDF) is an issue.
    pub fn remember_issue(&self, bytes: &[u8], issue: i64) -> Answer<()> {
        let md5 = crate::dev_hash::hex(&crate::dev_hash::md5(bytes));
        self.known.execute("INSERT OR REPLACE INTO known_issues (md5, size, issue_id) VALUES (?1, ?2, ?3)", params![md5, bytes.len() as i64, issue]).map_err(db_problem)?;
        Ok(())
    }

    /// The issue a file was remembered as.
    pub fn recognise_issue(&self, bytes: &[u8]) -> Answer<Option<Issue>> {
        let md5 = crate::dev_hash::hex(&crate::dev_hash::md5(bytes));
        let issue: Option<i64> = self.known.query_row("SELECT issue_id FROM known_issues WHERE md5 = ?1", [md5], |r| r.get(0)).optional().map_err(db_problem)?;
        match issue {
            Some(id) => self.issue(id),
            None => Ok(None),
        }
    }

    // ---------- Fetching files ----------

    /// Fetches one of an entry's files (or an issue's) into `zxdb/files/<entry>/`, and says where it is. A zip is
    /// unpacked into a folder of its own, keeping only the kinds of file Limoniter opens, and the main one (a program,
    /// else the first) is answered; what's unpacked is remembered by its checksum. A file fetched before isn't
    /// fetched again. Refused when it mayn't be fetched (`Download::refused`), is too big, or isn't what ZXDB's
    /// checksum says.
    pub fn fetch(&self, download: &Download, progress: &Progress) -> Answer<PathBuf> {
        if !download.fetchable {
            return Err(download.refused.clone().unwrap_or_else(|| crate::i18n::tr("Limoniter mayn't fetch this file.").to_string()));
        }
        let url = download.url.as_deref().ok_or_else(|| crate::i18n::tr("ZXDB doesn't say where on the web this file is.").to_string())?;
        let name = safe_name(&download.name);
        let zipped = ending(&name) == "zip";
        if !zipped && !known_kind(&name) {
            return Err(crate::i18n::tr("Limoniter doesn't open this kind of file.").to_string());
        }
        let most = if download.entry > 0 { MOST_FETCH } else { MOST_ISSUE };
        if download.size.is_some_and(|s| s > most) {
            return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
        }
        let folder = files_folder(&self.folder).join(if download.entry > 0 { download.entry.to_string() } else { "issues".to_string() });
        let place = folder.join(if zipped { name[..name.len() - 4].to_string() } else { name.clone() });
        if let Some(main) = already_fetched(&place, zipped) {
            return Ok(main);
        }
        let (reader, size) = crate::zxdb_import::open(url)?;
        if size.is_some_and(|s| s > most) {
            return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
        }
        progress.begin(Stage::Fetching, size.or(download.size).unwrap_or(0));
        let bytes = crate::zxdb_import::read_limited(reader, most, progress)?;
        if bytes.is_empty() {
            return Err(crate::i18n::tf!("{name} came back empty."));
        }
        if let Some(md5) = &download.md5
            && crate::dev_hash::hex(&crate::dev_hash::md5(&bytes)) != *md5
        {
            return Err(crate::i18n::tf!("{name} isn't the file ZXDB lists: its checksum is different."));
        }
        std::fs::create_dir_all(&folder).map_err(|e| crate::i18n::tf!("The ZXDB files folder couldn't be made: {e}"))?;
        let save = |path: &Path, bytes: &[u8]| std::fs::write(path, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", path.display()));
        if !zipped {
            let partial = folder.join(format!("{name}.part"));
            save(&partial, &bytes)?;
            std::fs::rename(&partial, &place).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", place.display()))?;
            if download.entry > 0 {
                self.remember_file(&bytes, download.entry, Some(download.id), &name)?;
            }
            return Ok(place);
        }
        let inside: Vec<(String, Vec<u8>)> = files_in_zip(&bytes).into_iter().filter(|(n, _)| known_kind(n)).collect();
        if inside.is_empty() {
            return Err(crate::i18n::tf!("There's nothing in {name} that Limoniter opens."));
        }
        // Unpacked beside where it goes, then put there whole.
        let partial = folder.join(format!("{}.part", place.file_name().and_then(|n| n.to_str()).unwrap_or("files")));
        let _ = std::fs::remove_dir_all(&partial);
        std::fs::create_dir_all(&partial).map_err(|e| crate::i18n::tf!("The ZXDB files folder couldn't be made: {e}"))?;
        for (file_name, file) in &inside {
            save(&partial.join(file_name), file)?;
        }
        let _ = std::fs::remove_dir_all(&place);
        std::fs::rename(&partial, &place).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", place.display()))?;
        if download.entry > 0 {
            for (file_name, file) in &inside {
                self.remember_file(file, download.entry, Some(download.id), file_name)?;
            }
        }
        already_fetched(&place, true).ok_or_else(|| crate::i18n::tf!("There's nothing in {name} that Limoniter opens."))
    }
}

/// How well known an entry is, as points added to a search's score: from the votes it has had on the sites ZXDB
/// keeps scores from.
fn popularity(votes: i64) -> i64 {
    ((votes.max(0) as f64 + 1.0).ln() * 20.0) as i64
}

/// Whether a web address has a `{pN}` in it.
fn page_placeholder_in(address: &str) -> bool {
    address.match_indices("{p").any(|(at, _)| page_placeholder(&address[at..]).is_some())
}

/// A magazine's name for comparing: its words, without a "The" before them.
pub(crate) fn magazine_key(name: &str) -> String {
    let words = words(name);
    let words = if words.len() > 1 && words[0] == "the" { &words[1..] } else { &words[..] };
    words.join(" ")
}

/// How alike two names are, from 0 to 1: the same is 1, one inside the other nearly so, and otherwise the share of
/// their pairs of letters they have in common (so a letter read wrongly still leaves them close).
pub(crate) fn likeness(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let (a, b) = (a.replace(' ', ""), b.replace(' ', ""));
    if a == b {
        return 0.98;
    }
    let pairs = |s: &str| -> Vec<(char, char)> {
        let chars: Vec<char> = s.chars().collect();
        chars.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let (mut left, right) = (pairs(&a), pairs(&b));
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let total = left.len() + right.len();
    let mut shared = 0;
    for pair in &right {
        if let Some(at) = left.iter().position(|p| p == pair) {
            left.swap_remove(at);
            shared += 1;
        }
    }
    let dice = 2.0 * shared as f64 / total as f64;
    let contained = a.len().min(b.len()) >= 4 && (a.contains(&b) || b.contains(&a));
    if contained { dice.max(0.9) } else { dice }
}

/// Why a file mayn't be fetched, if it mayn't.
fn refusal(link: &str, name: &str, kind: FileKind, has_address: bool, owner: &Availability) -> Option<String> {
    if link.starts_with("/denied/") || (kind.is_program() && !owner.programs_fetchable()) {
        return Some(if owner.text.is_empty() || owner.status != Status::Denied {
            crate::i18n::tr("Its owner doesn't allow it to be given away.").to_string()
        } else {
            crate::i18n::tf!("Its owner doesn't allow it to be given away ({}).", owner.text)
        });
    }
    if kind == FileKind::Link {
        return Some(crate::i18n::tr("This is a web page about it rather than a file.").to_string());
    }
    if !has_address {
        return Some(crate::i18n::tr("ZXDB doesn't say where on the web this file is.").to_string());
    }
    if ending(name) != "zip" && !known_kind(name) {
        return Some(crate::i18n::tr("Limoniter doesn't open this kind of file.").to_string());
    }
    None
}

/// The main file in a folder a zip was unpacked into (a program, else the first by name), or the file itself;
/// None if it isn't there yet.
fn already_fetched(place: &Path, zipped: bool) -> Option<PathBuf> {
    if !zipped {
        return std::fs::metadata(place).is_ok_and(|m| m.is_file() && m.len() > 0).then(|| place.to_path_buf());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(place).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
    files.sort();
    let program = files.iter().find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_program_name)).cloned();
    program.or_else(|| files.into_iter().next())
}

/// The files in a zip (none if it isn't one): each one's safe name, without its folders, and its bytes. Only the
/// first few, and none that unpack too big.
pub fn files_in_zip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Vec::new();
    }
    let Ok(zip) = crate::media::zip::Zip::open(Arc::new(bytes.to_vec())) else { return Vec::new() };
    let sizes: HashMap<String, u64> = zip.rows().into_iter().map(|r| (r.path, r.size)).collect();
    let mut files = Vec::new();
    for path in zip.file_names().into_iter().take(MOST_IN_ZIP) {
        if sizes.get(&path).is_some_and(|s| *s > MOST_UNPACKED) {
            continue;
        }
        let Some(Ok(file)) = zip.read_path(&path) else { continue };
        let name = safe_name(path.rsplit('/').next().unwrap_or(&path));
        if !files.iter().any(|(n, _): &(String, Vec<u8>)| *n == name) {
            files.push((name, file));
        }
    }
    files
}

/// The names on a Spectrum tape's headers (a `.tap` or `.tzx`), leaving out the ones that say nothing about what it
/// is ("loader", "screen"...).
pub fn tape_names(name: &str, bytes: &[u8]) -> Vec<String> {
    let tape = bytes.starts_with(b"ZXTape!\x1A") || ending(name) == "tap";
    if !tape {
        return Vec::new();
    }
    const SAYS_NOTHING: [&str; 22] = ["loader", "loading", "load", "screen", "scr", "screens", "code", "data", "game", "program", "basic", "main", "boot", "run", "part", "side", "block", "bytes", "mc", "level", "levels", "music"];
    let (blocks, _) = crate::basic::tape_blocks(bytes);
    let mut names: Vec<String> = Vec::new();
    for block in blocks {
        if block.len() != 19 || block[0] != 0 {
            continue;
        }
        let header: String = block[2..12].iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' }).collect();
        let header = header.trim_end().to_string();
        let key = title_key(&header);
        let generic = key.len() < 3 || SAYS_NOTHING.contains(&key.trim_end_matches(char::is_numeric));
        if !generic && !names.contains(&header) {
            names.push(header);
        }
    }
    names
}

// ---------- Pictures ----------

/// A Spectrum screen (a `.scr`) as a picture, with a border of its colour around it when one's given.
pub fn screen_image(scr: &[u8], border: Option<u8>) -> Option<eframe::egui::ColorImage> {
    use crate::zx_screen::{Screen, colour};
    let screen = Screen::from_scr(scr)?;
    let (edge_x, edge_y) = if border.is_some() { (32, 24) } else { (0, 0) };
    let (width, height) = (256 + 2 * edge_x, 192 + 2 * edge_y);
    let paper = colour(border.unwrap_or(7) & 7, false);
    let mut pixels = vec![paper; width * height];
    for y in 0..192 {
        for x in 0..256 {
            let attribute = screen.attributes[(y / 8) * 32 + x / 8];
            let bright = attribute & 64 != 0;
            let index = if screen.pixels[y * 256 + x] { attribute & 7 } else { (attribute >> 3) & 7 };
            pixels[(y + edge_y) * width + x + edge_x] = colour(index, bright);
        }
    }
    Some(eframe::egui::ColorImage::new([width, height], pixels))
}

/// A fetched picture to show: a Spectrum screen drawn (with its border, when known), anything else as it is.
pub fn picture(path: &Path, border: Option<u8>) -> Answer<catalogue::Picture> {
    let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", path.display()))?;
    let ending = ending(&path.to_string_lossy());
    if ending == "scr" {
        return screen_image(&bytes, border).map(catalogue::Picture::Drawn).ok_or_else(|| crate::i18n::tr("A Spectrum screen needs 6912 bytes from where it starts.").to_string());
    }
    Ok(catalogue::Picture::Encoded { bytes, ending })
}

// ---------- The catalogue source ----------

/// ZXDB as one of Limoniter's catalogues: one database kept open, opened when first asked.
pub struct Zxdb {
    folder: PathBuf,
    db: Mutex<Option<Db>>,
    /// Where the dump and its commits are fetched from (the tests point these at files).
    dump: String,
    commits: String,
}

impl Zxdb {
    pub fn new(folder: PathBuf) -> Zxdb {
        Zxdb::with_addresses(folder, crate::zxdb_import::DUMP_URL, crate::zxdb_import::COMMITS_URL)
    }

    pub fn with_addresses(folder: PathBuf, dump: &str, commits: &str) -> Zxdb {
        Zxdb { folder, db: Mutex::new(None), dump: dump.to_string(), commits: commits.to_string() }
    }

    /// The folder it's kept in.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Works with the open database, opening it first if need be.
    pub fn with<T>(&self, work: impl FnOnce(&Db) -> Answer<T>) -> Answer<T> {
        let mut held = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() {
            *held = Some(Db::open(&self.folder)?);
        }
        work(held.as_ref().expect("opened just now"))
    }
}

impl catalogue::Source for Zxdb {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn credit(&self) -> String {
        crate::i18n::tr("From ZXDB, the open database of Sinclair software (ODbL)").to_string()
    }

    fn machines(&self) -> &'static [&'static str] {
        &MACHINES
    }

    fn installed(&self) -> bool {
        database_path(&self.folder).is_file()
    }

    fn fetch_or_update(&self, progress: &Progress) -> Result<(), String> {
        let (temp, kept) = crate::zxdb_import::fetch_and_convert(&self.folder, &self.dump, Some(&self.commits), progress)?;
        // The old database is closed before the new one takes its place.
        let mut held = self.db.lock().unwrap_or_else(|e| e.into_inner());
        *held = None;
        crate::zxdb_import::install(&temp, &self.folder, &kept)
    }

    fn check_for_update(&self) -> Result<Option<String>, String> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Ok(crate::zxdb_import::check_for_update(&self.folder, &self.commits, now)?.map(|v| if v.name.is_empty() { v.committed } else { v.name }))
    }

    fn about(&self) -> Option<String> {
        let kept = crate::zxdb_import::kept(&self.folder);
        let date = kept.committed.or(kept.made).map(|d| d.chars().take(10).collect::<String>());
        match (kept.version, date) {
            (Some(version), Some(date)) => Some(crate::i18n::tf!("{version}, {date}")),
            (Some(version), None) => Some(version),
            (None, Some(date)) => Some(date),
            (None, None) => None,
        }
    }

    fn summary(&self) -> String {
        crate::i18n::tr("The open database of Sinclair software: every Spectrum, ZX80, ZX81 and Next title, its authors, releases, files and magazine references. Under the ODbL; Limoniter fetches it from its GitHub page and converts it here.").to_string()
    }

    fn download_size(&self) -> u64 {
        27_000_000
    }

    fn genres(&self) -> Result<Vec<String>, String> {
        self.with(Db::genres)
    }

    fn search(&self, query: &Query) -> Result<Vec<Hit>, String> {
        self.with(|db| db.search(query))
    }

    fn entry(&self, id: i64) -> Result<Option<Entry>, String> {
        self.with(|db| db.entry(id))
    }

    fn label(&self, id: i64) -> Result<Option<Label>, String> {
        self.with(|db| db.label(id))
    }

    fn recognise(&self, bytes: &[u8], name: &str) -> Result<Vec<Hit>, String> {
        self.with(|db| db.recognise_file(bytes, name))
    }

    fn fetch_file(&self, download: &Download, progress: &Progress) -> Result<PathBuf, String> {
        self.with(|db| db.fetch(download, progress))
    }

    fn magazines(&self) -> Result<Vec<Magazine>, String> {
        self.with(Db::magazines)
    }

    fn issues(&self, magazine: i64) -> Result<Vec<Issue>, String> {
        self.with(|db| db.issues(magazine))
    }

    fn issue(&self, id: i64) -> Result<Option<Issue>, String> {
        self.with(|db| db.issue(id))
    }

    fn find_issue(&self, magazine: &str, number: Option<i32>, year: Option<i32>, month: Option<u32>) -> Result<Vec<Issue>, String> {
        self.with(|db| db.find_issue(magazine, number, year, month))
    }

    fn type_ins(&self, issue: i64) -> Result<Vec<TypeIn>, String> {
        self.with(|db| db.type_ins(issue))
    }

    fn recognise_issue(&self, bytes: &[u8]) -> Result<Option<Issue>, String> {
        self.with(|db| db.recognise_issue(bytes))
    }

    fn remember_issue(&self, bytes: &[u8], issue: i64) -> Result<(), String> {
        self.with(|db| db.remember_issue(bytes, issue))
    }
}

#[cfg(test)]
#[path = "zxdb_tests.rs"]
pub(crate) mod tests;

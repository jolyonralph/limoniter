//! Checksum lists (DAT files) as a catalogue: what each file of an old program should hold, from the lists that
//! TOSEC, No-Intro, Redump and others keep, so that a file Limoniter opens can be named by its checksum.
//!
//! - **Reading**: Logiqx's XML (what TOSEC, No-Intro and Redump publish) and ClrMamePro's text lists, each game with
//!   its files' names, sizes, CRC-32, MD5 and SHA-1, whichever are given, and the list's own name, version, author and
//!   homepage, kept for the credit.
//! - **Keeping**: in `catalogue/dats.sqlite` in Limoniter's data folder, one list to a row. Only the lists for
//!   machines Limoniter knows are kept; `Added::left_out` says how many weren't.
//! - **TOSEC's names** (`Manic Miner (1983)(Bug-Byte)(GB)[cr Fred][a]`) are taken apart into the title, year,
//!   publisher, country, language and the flags of the TOSEC naming convention, which are said plainly ("cracked by
//!   Fred", "alternate", "bad dump").
//! - **Getting them**: TOSEC's complete pack (about 100 MB) is fetched from tosecdev.org when the person asks, the
//!   newest one that its downloads page lists. No-Intro asks each person to accept its terms on its own site, so
//!   Limoniter never fetches from there: the person downloads the lists and adds them (`add_lists`).
//! - **Asking**: `DatSource` is one of the catalogue's sources. It finds titles in the lists and names a file by its
//!   CRC-32 and size (the cheap way), confirmed by its MD5 or SHA-1 when the list gives one.
//!
//! The lists are other people's work: TOSEC's by the TOSEC team (tosecdev.org), No-Intro's by the No-Intro project.
//! Limoniter never ships them; each person fetches or adds their own, and they stay on that person's computer.

use crate::catalogue::{
    Availability, Download, Entry, FileKind, Hit, Label, LabelRef, Note, Progress, Query, Release, Stage, Status, Why,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

/// Whose the lists are, and how Limoniter keeps to what they ask.
pub const LICENCE: &str = include_str!("../data/licences/checksum-lists.txt");
pub const SOURCE_ID: &str = "dats";
pub const NAME: &str = "Checksum lists";
/// TOSEC's downloads page, where its newest complete pack is found.
pub const TOSEC_DOWNLOADS: &str = "https://www.tosecdev.org/downloads";

/// The version of how the lists are kept: a database kept differently is made again.
pub const FORMAT: &str = "1";
/// How often the web is asked whether TOSEC has a newer pack, in seconds: a month.
pub const CHECK_EVERY: u64 = 30 * 24 * 3600;

/// The most a pack of lists may be, and the most one list may be, unpacked.
const MOST_PACK: u64 = 400 << 20;
const MOST_LIST: u64 = 256 << 20;
const MOST_PAGE: u64 = 4 << 20;
/// The most hits a search gives when it isn't told.
const MOST_HITS: usize = 200;

type Answer<T> = Result<T, String>;

// ---------- Which machines ----------

const SPECTRUMS: &[&str] = &["spectrum48", "spectrum128", "spectrum+3"];
const DRAGONS: &[&str] = &["dragon32", "dragon64"];

/// TOSEC's names for machines (the words before a list's first " - "), as Limoniter's own machine ids.
const TOSEC_SYSTEMS: &[(&str, &[&str])] = &[
    ("Sinclair ZX Spectrum", SPECTRUMS),
    ("Sinclair ZX81", &["zx81"]),
    ("Sinclair ZX80", &["zx80"]),
    ("Sinclair QL", &["ql"]),
    ("Jupiter Cantab Jupiter Ace", &["jupiterace"]),
    ("Commodore C64", &["c64"]),
    ("Commodore C128", &["c128"]),
    ("Commodore VIC20", &["vic20"]),
    ("Commodore C16, C116 & Plus-4", &["plus4"]),
    ("Commodore PET", &["pet"]),
    ("Commodore Amiga", &["amiga"]),
    ("Acorn BBC", &["bbc"]),
    ("Acorn BBC Master", &["bbc"]),
    ("Amstrad CPC", &["cpc"]),
    ("Atari ST", &["atarist"]),
    ("Atari 8bit", &["atari8"]),
    ("Atari 2600 & VCS", &["atari2600"]),
    ("Atari 7800", &["atari7800"]),
    ("Dragon Data Dragon", DRAGONS),
    ("Tandy Radio Shack TRS-80 Color Computer", &["coco"]),
    ("IBM PC Compatibles", &["pc"]),
    ("Apple II", &["apple2"]),
    ("MSX MSX", &["msx"]),
    ("MSX MSX2", &["msx"]),
    ("MSX MSX2+", &["msx"]),
    ("MSX TurboR", &["msx"]),
    ("GCE Vectrex", &["vectrex"]),
    ("Sega Mega Drive & Genesis", &["megadrive"]),
    ("Sega Mark III & Master System", &["mastersystem"]),
    ("Sega Game Gear", &["gamegear"]),
    ("Sega Game 1000", &["sg1000"]),
    ("Coleco ColecoVision", &["colecovision"]),
    ("Nintendo Game Boy", &["gameboy"]),
    ("Nintendo Game Boy Color", &["gameboy"]),
    ("Nintendo Famicom & Entertainment System", &["nes"]),
    ("Nintendo Super Famicom & Super Entertainment System", &["snes"]),
];

/// The names other lists (No-Intro's, Redump's) give a machine, in lower case and without their trailing brackets
/// ("Nintendo - Nintendo Entertainment System (Headered)" is the first of these).
const PLAIN_SYSTEMS: &[(&str, &[&str])] = &[
    ("atari - 2600", &["atari2600"]),
    ("atari - 7800", &["atari7800"]),
    ("atari - 8-bit family", &["atari8"]),
    ("atari - 8-bit", &["atari8"]),
    ("atari - st", &["atarist"]),
    ("nintendo - game boy", &["gameboy"]),
    ("nintendo - game boy color", &["gameboy"]),
    ("nintendo - nintendo entertainment system", &["nes"]),
    ("nintendo - family computer disk system", &["nes"]),
    ("nintendo - super nintendo entertainment system", &["snes"]),
    ("sega - mega drive - genesis", &["megadrive"]),
    ("sega - master system - mark iii", &["mastersystem"]),
    ("sega - game gear", &["gamegear"]),
    ("sega - sg-1000", &["sg1000"]),
    ("coleco - colecovision", &["colecovision"]),
    ("gce - vectrex", &["vectrex"]),
    ("commodore - plus-4", &["plus4"]),
    ("commodore - vic-20", &["vic20"]),
    ("commodore - 64", &["c64"]),
    ("commodore - commodore 64", &["c64"]),
    ("commodore - 128", &["c128"]),
    ("commodore - amiga", &["amiga"]),
    ("microsoft - msx", &["msx"]),
    ("microsoft - msx2", &["msx"]),
    ("microsoft - msx2+", &["msx"]),
    ("sinclair - zx spectrum", SPECTRUMS),
    ("sinclair - zx spectrum +3", &["spectrum+3"]),
    ("sinclair - zx81", &["zx81"]),
    ("sinclair - ql", &["ql"]),
    ("amstrad - cpc", &["cpc"]),
    ("acorn - bbc micro", &["bbc"]),
    ("apple - apple ii", &["apple2"]),
    ("tandy radio shack - trs-80 color computer", &["coco"]),
    ("dragon data - dragon 32-64", DRAGONS),
    ("ibm - pc and compatibles", &["pc"]),
];

/// Every machine a list can be for, as Limoniter's own ids.
pub(crate) const MACHINES: &[&str] = &[
    "spectrum48", "spectrum128", "spectrum+3", "zx81", "zx80", "ql", "jupiterace", "c64", "c128", "vic20", "plus4", "pet", "amiga", "bbc", "cpc", "atarist", "atari8", "atari2600", "atari7800", "dragon32", "dragon64", "coco", "pc", "apple2", "msx", "vectrex", "megadrive", "mastersystem", "gamegear", "sg1000", "colecovision", "gameboy", "nes", "snes",
];

/// The machines a list is for, as Limoniter's own ids; none when Limoniter doesn't know the machine, and the list is
/// left out. `tosec` says the list is TOSEC's, which names its machine before the first " - ".
pub fn machines_for(list_name: &str, tosec: bool) -> &'static [&'static str] {
    if tosec {
        let system = list_name.split(" - ").next().unwrap_or("").trim();
        return TOSEC_SYSTEMS.iter().find(|(name, _)| name.eq_ignore_ascii_case(system)).map_or(&[], |(_, machines)| machines);
    }
    // The brackets No-Intro adds ("(Headered)", "(Parent-Clone)") say nothing about the machine.
    let lower = list_name.to_lowercase();
    let plain = lower.split(" (").next().unwrap_or("").trim();
    PLAIN_SYSTEMS.iter().find(|(name, _)| *name == plain).map_or(&[], |(_, machines)| machines)
}

/// The machines a game is for: its list's, narrowed by what a TOSEC name says a Spectrum needs.
fn machines_of_game(list: &[&'static str], requirements: &[String]) -> Vec<&'static str> {
    if !list.contains(&"spectrum48") || requirements.is_empty() {
        return list.to_vec();
    }
    let mut found: Vec<&'static str> = Vec::new();
    for need in requirements {
        let id = match need.to_lowercase().as_str() {
            "16k" | "48k" => "spectrum48",
            "128k" | "+2" => "spectrum128",
            "+3" | "+2a" => "spectrum+3",
            _ => continue,
        };
        if !found.contains(&id) {
            found.push(id);
        }
    }
    if found.is_empty() { list.to_vec() } else { found }
}

// ---------- The lists' own formats ----------

/// A list's own details, kept for the credit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub description: String,
    pub version: String,
    pub date: String,
    pub author: String,
    pub homepage: String,
    pub url: String,
    pub category: String,
}

/// One file of a game, as the list gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatFile {
    pub name: String,
    pub size: Option<u64>,
    pub crc: Option<u32>,
    /// Lower case hex.
    pub md5: Option<String>,
    pub sha1: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatGame {
    pub name: String,
    pub year: Option<String>,
    pub manufacturer: Option<String>,
    pub files: Vec<DatFile>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dat {
    pub header: Header,
    pub games: Vec<DatGame>,
}

fn hex_of(text: &str, length: usize) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    (text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit())).then_some(text)
}

fn file_from(name: &str, size: Option<&str>, crc: Option<&str>, md5: Option<&str>, sha1: Option<&str>) -> DatFile {
    DatFile {
        name: name.to_string(),
        size: size.and_then(|s| s.trim().parse().ok()),
        // Some lists leave out the leading zeros.
        crc: crc.and_then(|c| u32::from_str_radix(c.trim().trim_start_matches("0x"), 16).ok()),
        md5: md5.and_then(|m| hex_of(m, 32)),
        sha1: sha1.and_then(|s| hex_of(s, 40)),
    }
}

fn parse_xml(text: &str) -> Answer<Dat> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let document = roxmltree::Document::parse_with_options(text, options).map_err(|e| crate::i18n::tf!("The checksum list couldn't be read: {e}"))?;
    let root = document.root_element();
    let mut dat = Dat::default();
    let words = |node: roxmltree::Node, name: &str| node.children().find(|c| c.has_tag_name(name)).and_then(|c| c.text()).map(|t| t.trim().to_string()).unwrap_or_default();
    for node in root.children().filter(roxmltree::Node::is_element) {
        match node.tag_name().name() {
            "header" => {
                dat.header = Header {
                    name: words(node, "name"),
                    description: words(node, "description"),
                    version: words(node, "version"),
                    date: words(node, "date"),
                    author: words(node, "author"),
                    homepage: words(node, "homepage"),
                    url: words(node, "url"),
                    category: words(node, "category"),
                }
            }
            "game" | "machine" | "software" | "resource" => {
                let mut game = DatGame { name: node.attribute("name").unwrap_or("").to_string(), ..Default::default() };
                let year = words(node, "year");
                game.year = (!year.is_empty()).then_some(year);
                let maker = words(node, "manufacturer");
                game.manufacturer = (!maker.is_empty()).then_some(maker);
                for file in node.children().filter(|c| c.is_element() && matches!(c.tag_name().name(), "rom" | "disk" | "file")) {
                    game.files.push(file_from(file.attribute("name").unwrap_or(""), file.attribute("size"), file.attribute("crc"), file.attribute("md5"), file.attribute("sha1")));
                }
                dat.games.push(game);
            }
            _ => {}
        }
    }
    if dat.header.name.is_empty() && dat.games.is_empty() {
        return Err(crate::i18n::tr("That isn't a checksum list.").to_string());
    }
    Ok(dat)
}

/// A ClrMamePro list's block: `name ( key value key value child ( ... ) )`.
#[derive(Default)]
struct Block {
    name: String,
    fields: Vec<(String, String)>,
    children: Vec<Block>,
}

impl Block {
    fn field(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, PartialEq)]
enum Token {
    Open,
    Close,
    Word(String),
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => out.push(Token::Open),
            ')' => out.push(Token::Close),
            '"' => {
                let mut word = String::new();
                for next in chars.by_ref() {
                    if next == '"' {
                        break;
                    }
                    word.push(next);
                }
                out.push(Token::Word(word));
            }
            c if c.is_whitespace() => {}
            c => {
                let mut word = String::from(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next == '(' || next == ')' {
                        break;
                    }
                    word.push(next);
                    chars.next();
                }
                out.push(Token::Word(word));
            }
        }
    }
    out
}

/// A block's contents, after its opening bracket.
fn block(tokens: &[Token], at: &mut usize, name: String) -> Block {
    let mut found = Block { name, ..Default::default() };
    while *at < tokens.len() {
        match &tokens[*at] {
            Token::Close => {
                *at += 1;
                return found;
            }
            Token::Open => *at += 1,
            Token::Word(key) => {
                *at += 1;
                match tokens.get(*at) {
                    Some(Token::Open) => {
                        *at += 1;
                        let child = block(tokens, at, key.clone());
                        found.children.push(child);
                    }
                    Some(Token::Word(value)) => {
                        found.fields.push((key.clone(), value.clone()));
                        *at += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    found
}

fn parse_clrmamepro(text: &str) -> Answer<Dat> {
    let tokens = tokens(text);
    let mut at = 0;
    let mut dat = Dat::default();
    while at < tokens.len() {
        let Token::Word(name) = &tokens[at] else {
            at += 1;
            continue;
        };
        at += 1;
        if tokens.get(at) != Some(&Token::Open) {
            continue;
        }
        at += 1;
        let top = block(&tokens, &mut at, name.to_lowercase());
        let field = |key: &str| top.field(key).unwrap_or("").to_string();
        match top.name.as_str() {
            "clrmamepro" | "header" | "romvault" => {
                dat.header = Header { name: field("name"), description: field("description"), version: field("version"), date: field("date"), author: field("author"), homepage: field("homepage"), url: field("url"), category: field("category") }
            }
            "game" | "machine" | "resource" | "set" => {
                let mut game = DatGame { name: field("name"), year: top.field("year").map(str::to_string), manufacturer: top.field("manufacturer").map(str::to_string), files: Vec::new() };
                for file in top.children.iter().filter(|c| matches!(c.name.as_str(), "rom" | "disk")) {
                    game.files.push(file_from(file.field("name").unwrap_or(""), file.field("size"), file.field("crc"), file.field("md5"), file.field("sha1")));
                }
                dat.games.push(game);
            }
            _ => {}
        }
    }
    if dat.header.name.is_empty() && dat.games.is_empty() {
        return Err(crate::i18n::tr("That isn't a checksum list.").to_string());
    }
    Ok(dat)
}

/// Reads a list in either format (Logiqx's XML, or ClrMamePro's text).
pub fn parse_dat(bytes: &[u8]) -> Answer<Dat> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    if text.trim_start().starts_with('<') { parse_xml(&text) } else { parse_clrmamepro(&text) }
}

// ---------- TOSEC's names ----------

/// What a TOSEC name says: `Title v1.1 (1984)(Publisher)(GB)(en)(Disk 1 of 2)[cr Name][a]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TosecName {
    pub title: String,
    /// "v1.1", "Rev 3", as written after the title.
    pub version: Option<String>,
    /// As written: "1984", "198x", "19xx", "1984-05".
    pub year: Option<String>,
    pub publisher: Option<String>,
    pub countries: Vec<String>,
    pub languages: Vec<String>,
    /// "Commercial", "Freeware", "Public domain"... in words.
    pub copyright: Option<String>,
    /// "alpha", "beta", "prototype"... in words.
    pub development: Option<String>,
    pub demo: Option<String>,
    /// What the machine needs ("16K", "128K", "+3").
    pub requirements: Vec<String>,
    /// "Disk 1 of 2", "Side A".
    pub parts: Vec<String>,
    /// Anything else in round brackets, as written.
    pub other: Vec<String>,
    /// The square-bracket flags, each plainly ("cracked by Fred", "alternate").
    pub flags: Vec<String>,
    /// Whether a flag says the dump is bad.
    pub bad: bool,
}

impl TosecName {
    /// The flags and what else the name says about the dump, in plain words, one line.
    pub fn plain(&self) -> String {
        let mut words: Vec<String> = Vec::new();
        if let Some(d) = &self.demo {
            words.push(d.clone());
        }
        words.extend(self.development.iter().cloned());
        words.extend(self.parts.iter().cloned());
        words.extend(self.flags.iter().cloned());
        words.join(", ")
    }

    /// The year as a number, when it gives one (a decade or "19xx" gives none).
    pub fn year_number(&self) -> Option<i32> {
        let text = self.year.as_deref()?;
        let digits: String = text.chars().take(4).collect();
        digits.parse().ok().filter(|y| (1940..=2100).contains(y))
    }
}

fn is_year(text: &str) -> bool {
    let first: String = text.chars().take(4).collect();
    first.len() == 4 && first.chars().enumerate().all(|(i, c)| c.is_ascii_digit() || (i >= 2 && (c == 'x' || c == 'X' || c == '?'))) && (first.starts_with("19") || first.starts_with("20") || first.starts_with("18"))
}

fn is_country(text: &str) -> bool {
    text.split('-').all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_uppercase())) && !text.is_empty()
}

fn is_language(text: &str) -> bool {
    (text.len() == 2 && text.bytes().all(|b| b.is_ascii_lowercase())) || text.split('-').all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_lowercase())) || (text.len() == 2 && text.starts_with('M') && text.as_bytes()[1].is_ascii_digit())
}

fn copyright_words(code: &str) -> Option<&'static str> {
    Some(match code {
        "CW" => "commercial, with a licence",
        "CW-R" => "commercial, registered",
        "FW" => "freeware",
        "GW" => "giftware",
        "GW-R" => "giftware, registered",
        "LW" => "licenceware",
        "PD" => "public domain",
        "SW" => "shareware",
        "SW-R" => "shareware, registered",
        _ => return None,
    })
}

/// A flag in square brackets, in plain words; whether it says the dump is bad.
fn flag_words(inside: &str) -> (String, bool) {
    let inside = inside.trim();
    if inside == "!" {
        return ("verified good dump".to_string(), false);
    }
    let code_end = inside.find(|c: char| c == ' ' || c.is_ascii_digit()).unwrap_or(inside.len());
    let (code, rest) = inside.split_at(code_end);
    let detail = rest.trim_start_matches(|c: char| c.is_ascii_digit()).trim();
    let with = |what: &str, joiner: &str| match (detail.is_empty(), joiner.is_empty()) {
        (true, _) => what.to_string(),
        (false, true) => format!("{what} {detail}"),
        (false, false) => format!("{what} {joiner} {detail}"),
    };
    match code {
        "cr" => (with("cracked", "by"), false),
        "f" => (with("fixed", "to"), false),
        "h" => (with("hacked", "by"), false),
        "m" => (with("modified", "by"), false),
        "p" => (with("pirate copy", "by"), false),
        "t" => (with("trained", "with"), false),
        "tr" => (with("translated", "into"), false),
        "o" => ("over dump".to_string(), false),
        "u" => ("under dump".to_string(), false),
        "v" => (with("virus", "called"), false),
        "b" => ("bad dump".to_string(), true),
        "a" => ("alternate".to_string(), false),
        "aka" => (with("also known as", ""), false),
        _ => (inside.to_string(), false),
    }
}

/// Takes a TOSEC name apart. A name that isn't in the convention gives the whole name as its title.
pub fn parse_tosec(name: &str) -> TosecName {
    let mut out = TosecName::default();
    // The title ends at the first bracket that follows a space.
    let cut = name.char_indices().zip(name.chars().skip(1)).find(|((i, c), next)| *i > 0 && *c == ' ' && (*next == '(' || *next == '[')).map(|((i, _), _)| i);
    let (title, rest) = match cut {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    };
    let mut title = title.trim().to_string();
    // A version at the end of the title: "v1.1", "Rev 3".
    let parts: Vec<&str> = title.split(' ').collect();
    if let Some(last) = parts.last()
        && parts.len() > 1
        && last.len() > 1
        && last.starts_with('v')
        && last.as_bytes()[1].is_ascii_digit()
    {
        out.version = Some((*last).to_string());
        title = parts[..parts.len() - 1].join(" ");
    } else if parts.len() > 2 && parts[parts.len() - 2] == "Rev" {
        out.version = Some(format!("Rev {}", parts[parts.len() - 1]));
        title = parts[..parts.len() - 2].join(" ");
    }
    out.title = title;
    // The groups after it.
    let mut round = 0;
    let mut chars = rest.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        let close = match c {
            '(' => ')',
            '[' => ']',
            _ => continue,
        };
        let mut depth = 1;
        let mut end = None;
        for (i, d) in chars.by_ref() {
            if d == c {
                depth += 1;
            } else if d == close {
                depth -= 1;
                if depth == 0 {
                    end = Some(i);
                    break;
                }
            }
        }
        let Some(end) = end else { break };
        let inside = &rest[start + 1..end];
        if c == '[' {
            let (words, bad) = flag_words(inside);
            out.bad |= bad;
            out.flags.push(words);
            continue;
        }
        round += 1;
        if round == 1 && is_year(inside) {
            out.year = Some(inside.to_string());
            continue;
        }
        if out.year.is_some() && out.publisher.is_none() && round == 2 {
            if inside != "-" {
                out.publisher = Some(inside.to_string());
            }
            continue;
        }
        let lower = inside.to_lowercase();
        if let Some(words) = copyright_words(inside) {
            out.copyright = Some(words.to_string());
        } else if lower.starts_with("demo") {
            out.demo = Some(match lower.as_str() {
                "demo" => "demo".to_string(),
                other => format!("demo ({})", other.trim_start_matches("demo-")),
            });
        } else if matches!(lower.as_str(), "alpha" | "beta" | "preview" | "pre-release" | "proto") {
            out.development = Some(if lower == "proto" { "prototype".to_string() } else { lower.clone() });
        } else if ["disk ", "tape ", "side ", "part ", "file ", "cart ", "number "].iter().any(|p| lower.starts_with(p)) {
            out.parts.push(inside.to_string());
        } else if matches!(lower.as_str(), "16k" | "48k" | "128k" | "+2" | "+2a" | "+3") {
            out.requirements.push(inside.to_string());
        } else if is_country(inside) {
            out.countries.extend(inside.split('-').map(str::to_string));
        } else if is_language(inside) {
            out.languages.extend(inside.split('-').map(str::to_string));
        } else {
            out.other.push(inside.to_string());
        }
    }
    out
}

// ---------- Keeping the lists ----------

/// Where the lists are kept: `catalogue` in Limoniter's data folder.
pub fn folder() -> Option<PathBuf> {
    crate::settings::data_folder().map(|f| f.join("catalogue"))
}

pub fn database_path(folder: &Path) -> PathBuf {
    folder.join("dats.sqlite")
}

fn problem(e: rusqlite::Error) -> String {
    crate::i18n::tf!("The checksum lists couldn't be read: {e}")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS lists (
    id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL, description TEXT, version TEXT, date TEXT,
    author TEXT, homepage TEXT, url TEXT, family TEXT NOT NULL, category TEXT, machines TEXT NOT NULL,
    added INTEGER, games INTEGER, files INTEGER, origin TEXT);
CREATE TABLE IF NOT EXISTS games (
    id INTEGER PRIMARY KEY, list_id INTEGER NOT NULL, name TEXT NOT NULL, title TEXT NOT NULL, version TEXT, year INTEGER,
    year_text TEXT, publisher TEXT, flags TEXT, bad INTEGER NOT NULL DEFAULT 0, region TEXT, machines TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS games_list ON games (list_id);
CREATE TABLE IF NOT EXISTS files (id INTEGER PRIMARY KEY, game_id INTEGER NOT NULL, name TEXT NOT NULL, size INTEGER, crc INTEGER, md5 TEXT, sha1 TEXT);
CREATE INDEX IF NOT EXISTS files_game ON files (game_id);
CREATE INDEX IF NOT EXISTS files_crc ON files (crc, size) WHERE crc IS NOT NULL;
CREATE INDEX IF NOT EXISTS files_sha1 ON files (sha1) WHERE crc IS NULL AND sha1 IS NOT NULL;
CREATE INDEX IF NOT EXISTS files_md5 ON files (md5) WHERE crc IS NULL AND sha1 IS NULL AND md5 IS NOT NULL;
";

/// Whose a list is, for the credit: from its own words.
fn family_of(header: &Header, tosec: bool) -> String {
    let all = format!("{} {} {} {}", header.name, header.author, header.homepage, header.url).to_lowercase();
    if tosec {
        "TOSEC".to_string()
    } else if all.contains("no-intro") {
        "No-Intro".to_string()
    } else if all.contains("redump") {
        "Redump".to_string()
    } else if !header.author.is_empty() {
        header.author.clone()
    } else {
        header.name.clone()
    }
}

fn is_tosec(header: &Header) -> bool {
    header.category.eq_ignore_ascii_case("TOSEC") || header.description.contains("(TOSEC-v")
}

/// What adding lists did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Added {
    /// Lists kept.
    pub lists: usize,
    pub games: u64,
    pub files: u64,
    /// Lists read but for machines Limoniter doesn't know, so not kept.
    pub left_out: usize,
    /// Files that weren't lists, or couldn't be read, with why.
    pub unreadable: Vec<String>,
}

impl Added {
    /// What was done, in a sentence.
    pub fn describe(&self) -> String {
        let mut text = crate::i18n::tf!("{} checksum lists added ({} games, {} files).", self.lists, self.games, self.files);
        if self.left_out > 0 {
            text.push(' ');
            text.push_str(&crate::i18n::tf!("{} lists for machines Limoniter doesn't know were left out.", self.left_out));
        }
        if !self.unreadable.is_empty() {
            text.push(' ');
            text.push_str(&crate::i18n::tf!("{} files couldn't be read as lists.", self.unreadable.len()));
        }
        text
    }
}

/// Lists being put in, in one go: nothing is kept unless all of it is (the whole of a pack, or of what the person
/// chose, goes in or none does).
pub struct Importer<'a> {
    db: &'a Connection,
    added: Added,
    origin: String,
    fts: bool,
    done: bool,
}

impl<'a> Importer<'a> {
    /// Starts. `replace_family` clears first the lists of that family (TOSEC's new pack replaces the old one's).
    pub fn begin(db: &'a Connection, origin: &str, replace_family: Option<&str>) -> Answer<Importer<'a>> {
        db.execute_batch(SCHEMA).map_err(problem)?;
        db.execute_batch("BEGIN").map_err(problem)?;
        let importer = Importer { db, added: Added::default(), origin: origin.to_string(), fts: false, done: false };
        if let Some(family) = replace_family {
            importer.clear(&format!("family = '{}'", family.replace('\'', "''")))?;
        }
        Ok(importer)
    }

    fn clear(&self, condition: &str) -> Answer<()> {
        let sql = format!(
            "DELETE FROM files WHERE game_id IN (SELECT g.id FROM games g JOIN lists l ON l.id = g.list_id WHERE l.{condition});
             DELETE FROM games WHERE list_id IN (SELECT id FROM lists WHERE {condition});
             DELETE FROM lists WHERE {condition};"
        );
        self.db.execute_batch(&sql).map_err(problem)
    }

    /// Adds the list in these bytes (a file's contents).
    pub fn add(&mut self, name: &str, bytes: &[u8]) -> Answer<()> {
        let dat = match parse_dat(bytes) {
            Ok(dat) => dat,
            Err(e) => {
                self.added.unreadable.push(format!("{name}: {e}"));
                return Ok(());
            }
        };
        let header = &dat.header;
        // Pictures' lists (TOSEC-PIX) describe screenshots and scans, not programs.
        if header.category.eq_ignore_ascii_case("TOSEC-PIX") {
            return Ok(());
        }
        let tosec = is_tosec(header);
        let list_name = if header.name.is_empty() { name.rsplit('/').next().unwrap_or(name).trim_end_matches(".dat").to_string() } else { header.name.clone() };
        let machines = machines_for(&list_name, tosec);
        if machines.is_empty() {
            self.added.left_out += 1;
            return Ok(());
        }
        let key = list_name.to_lowercase();
        self.clear(&format!("key = '{}'", key.replace('\'', "''")))?;
        let category = list_name.split(" - ").nth(1).filter(|c| !c.starts_with('[')).map(str::to_string);
        let family = family_of(header, tosec);
        let ids = format!(",{},", machines.join(","));
        self.db
            .execute(
                "INSERT INTO lists (key, name, description, version, date, author, homepage, url, family, category, machines, added, games, files, origin) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,0,0,?13)",
                params![key, list_name, header.description, header.version, header.date, header.author, header.homepage, header.url, family, category.filter(|_| tosec), ids, now() as i64, self.origin],
            )
            .map_err(problem)?;
        let list_id = self.db.last_insert_rowid();
        let (mut games, mut files) = (0u64, 0u64);
        {
            let mut add_game = self.db.prepare_cached("INSERT INTO games (list_id, name, title, version, year, year_text, publisher, flags, bad, region, machines) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)").map_err(problem)?;
            let mut add_file = self.db.prepare_cached("INSERT INTO files (game_id, name, size, crc, md5, sha1) VALUES (?1,?2,?3,?4,?5,?6)").map_err(problem)?;
            for game in &dat.games {
                let (title, version, year, year_text, publisher, flags, bad, region, game_machines) = if tosec {
                    let parsed = parse_tosec(&game.name);
                    let game_machines = machines_of_game(machines, &parsed.requirements);
                    (parsed.title.clone(), parsed.version.clone(), parsed.year_number(), parsed.year.clone(), parsed.publisher.clone(), parsed.plain(), parsed.bad, parsed.countries.join("-"), game_machines)
                } else {
                    let parsed = parse_plain(&game.name);
                    let year = game.year.as_deref().and_then(|y| y.trim().parse::<i32>().ok());
                    (parsed.0, None, year, game.year.clone(), game.manufacturer.clone(), parsed.1, game.name.contains("[b]"), parsed.2, machines.to_vec())
                };
                add_game.execute(params![list_id, game.name, title, version, year, year_text, publisher, (!flags.is_empty()).then_some(flags), bad, (!region.is_empty()).then_some(region), format!(",{},", game_machines.join(","))]).map_err(problem)?;
                let game_id = self.db.last_insert_rowid();
                games += 1;
                for file in &game.files {
                    add_file.execute(params![game_id, file.name, file.size.map(|s| s as i64), file.crc.map(i64::from), file.md5, file.sha1]).map_err(problem)?;
                    files += 1;
                }
            }
        }
        self.db.execute("UPDATE lists SET games = ?1, files = ?2 WHERE id = ?3", params![games as i64, files as i64, list_id]).map_err(problem)?;
        self.added.lists += 1;
        self.added.games += games;
        self.added.files += files;
        Ok(())
    }

    /// Makes the search index and keeps everything.
    pub fn finish(mut self) -> Answer<Added> {
        self.fts = crate::zxdb_import::has_fts5(self.db);
        if self.fts {
            self.db.execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS games_fts USING fts5(title, publisher, content = 'games', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2'); INSERT INTO games_fts (games_fts) VALUES ('rebuild');").map_err(problem)?;
        } else {
            self.db.execute_batch("DROP TABLE IF EXISTS games_fts;").map_err(problem)?;
        }
        let meta = [("format", FORMAT.to_string()), ("search", if self.fts { "fts5" } else { "plain" }.to_string()), ("updated", now().to_string())];
        for (key, value) in meta {
            self.db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)", params![key, value]).map_err(problem)?;
        }
        self.db.execute_batch("COMMIT").map_err(problem)?;
        self.done = true;
        Ok(std::mem::take(&mut self.added))
    }
}

impl Drop for Importer<'_> {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.db.execute_batch("ROLLBACK");
        }
    }
}

/// A No-Intro or Redump game's name taken apart: the title before its first bracket, the brackets' words as they are
/// ("Rev 1, Beta"), and the first bracket's, which is the region ("World", "USA, Europe").
fn parse_plain(name: &str) -> (String, String, String) {
    let Some(i) = name.find(" (") else { return (name.trim().to_string(), String::new(), String::new()) };
    let title = name[..i].trim().to_string();
    let groups: Vec<&str> = name[i..].split(['(', ')']).map(str::trim).filter(|g| !g.is_empty()).collect();
    let region = groups.first().map(|g| g.to_string()).unwrap_or_default();
    (title, groups.iter().skip(1).map(|g| g.to_string()).collect::<Vec<_>>().join(", "), region)
}

fn open_for_writing(folder: &Path) -> Answer<Connection> {
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", folder.display()))?;
    let db = Connection::open(database_path(folder)).map_err(problem)?;
    db.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA synchronous = OFF; PRAGMA cache_size = -64000;").map_err(problem)?;
    // A database made differently is thrown away: it holds only what can be added again.
    let format: Option<String> = db.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)).optional().unwrap_or(None);
    if let Some(format) = format
        && format != FORMAT
    {
        drop(db);
        let _ = std::fs::remove_file(database_path(folder));
        return open_for_writing(folder);
    }
    Ok(db)
}

/// Adds the lists in some files the person has chosen: DAT files, or zips of them (also zips in zips, one level).
/// A list added before (by its name) is replaced.
pub fn add_lists(folder: &Path, paths: &[PathBuf], progress: &Progress) -> Answer<Added> {
    let db = open_for_writing(folder)?;
    let mut importer = Importer::begin(&db, "added", None)?;
    let total: u64 = paths.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    progress.begin(Stage::Converting, total);
    let mut done = 0u64;
    for path in paths {
        if progress.stopping() {
            return Err(crate::i18n::tr("Stopped.").to_string());
        }
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        let head = {
            use std::io::Read;
            let mut head = [0u8; 4];
            let got = std::fs::File::open(path).and_then(|mut f| f.read(&mut head));
            match got {
                Ok(n) => head[..n].to_vec(),
                Err(e) => {
                    importer.added.unreadable.push(format!("{name}: {e}"));
                    continue;
                }
            }
        };
        if head.starts_with(b"PK\x03\x04") {
            match crate::media::FileSource::open(path).and_then(|source| crate::media::zip::Zip::open(std::sync::Arc::new(source))) {
                Ok(zip) => add_from_zip(&mut importer, &zip, &name, &|_| true, progress, done, size, 0)?,
                Err(e) => importer.added.unreadable.push(format!("{name}: {e}")),
            }
        } else if size > MOST_LIST {
            importer.added.unreadable.push(format!("{name}: {}", crate::i18n::tr("That's bigger than Limoniter will read.")));
        } else {
            match std::fs::read(path) {
                Ok(bytes) => importer.add(&name, &bytes)?,
                Err(e) => importer.added.unreadable.push(format!("{name}: {e}")),
            }
        }
        done += size;
        progress.set_done(done);
    }
    progress.begin(Stage::Indexing, 0);
    importer.finish()
}

/// Adds the lists in a zip (those `wanted` says, by their path), counting `span` bytes of progress from `base`.
#[allow(clippy::too_many_arguments)]
fn add_from_zip(importer: &mut Importer, zip: &crate::media::zip::Zip, label: &str, wanted: &dyn Fn(&str) -> bool, progress: &Progress, base: u64, span: u64, depth: u32) -> Answer<()> {
    let names: Vec<String> = zip.file_names().into_iter().filter(|n| wanted(n) && !n.split('/').any(|part| part == "TOSEC-PIX" || part == "CUEs")).collect();
    let count = names.len().max(1) as u64;
    for (i, path) in names.iter().enumerate() {
        if progress.stopping() {
            return Err(crate::i18n::tr("Stopped.").to_string());
        }
        progress.set_done(base + span * i as u64 / count);
        let lower = path.to_lowercase();
        let nested = lower.ends_with(".zip") && depth == 0;
        if !(lower.ends_with(".dat") || lower.ends_with(".xml") || nested) {
            continue;
        }
        let shown = format!("{label}: {path}");
        match zip.read_path(path) {
            Some(Ok(bytes)) if nested => match crate::media::zip::Zip::open(std::sync::Arc::new(bytes)) {
                Ok(inner) => add_from_zip(importer, &inner, &shown, &|_| true, progress, base + span * i as u64 / count, span / count, depth + 1)?,
                Err(e) => importer.added.unreadable.push(format!("{shown}: {e}")),
            },
            Some(Ok(bytes)) => importer.add(&shown, &bytes)?,
            Some(Err(e)) => importer.added.unreadable.push(format!("{shown}: {e}")),
            None => {}
        }
    }
    Ok(())
}

// ---------- TOSEC, from tosecdev.org ----------

/// The newest complete pack TOSEC lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    /// Its date ("2025-03-13"), which is TOSEC's version for the pack.
    pub version: String,
    /// Where it's fetched from.
    pub address: String,
}

/// An address a page links to, as a whole address.
pub(crate) fn resolve(page: &str, link: &str) -> String {
    let link = link.replace("&amp;", "&");
    if link.contains("://") {
        return link;
    }
    let (scheme, rest) = page.split_once("://").unwrap_or(("https", page));
    if link.starts_with('/') {
        let host = if scheme == "file" { "" } else { rest.split('/').next().unwrap_or("") };
        return format!("{scheme}://{host}{link}");
    }
    // A page given as a file (in the tests) may be a Windows path, with backslashes.
    let base = page.rsplit_once(['/', '\\']).map_or(page, |(b, _)| b);
    format!("{base}/{link}")
}

pub(crate) fn read_page(address: &str) -> Answer<String> {
    let (reader, _) = crate::zxdb_import::open(address)?;
    let bytes = crate::zxdb_import::read_limited(reader, MOST_PAGE, &Progress::default())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Finds TOSEC's newest complete pack from its downloads page: the page lists a folder for each pack, named by its
/// date, and the newest folder holds the link to download.
pub fn newest_pack(downloads: &str) -> Answer<Pack> {
    let not_understood = || crate::i18n::tr("TOSEC's downloads page wasn't what was expected.").to_string();
    let page = read_page(downloads)?;
    let folders = regex::Regex::new(r#"href="([^"]*downloads/category/\d+-(\d{4}-\d{2}-\d{2}))""#).map_err(|_| not_understood())?;
    // The dates are all in one form, so the newest is the greatest.
    let (link, version) = folders.captures_iter(&page).map(|c| (c[1].to_string(), c[2].to_string())).max_by(|a, b| a.1.cmp(&b.1)).ok_or_else(not_understood)?;
    let folder_page = read_page(&resolve(downloads, &link))?;
    let downloads_in = regex::Regex::new(r#"href="([^"]*[?&]download=[^"]*)""#).map_err(|_| not_understood())?;
    let found: Vec<String> = downloads_in.captures_iter(&folder_page).map(|c| c[1].to_string()).collect();
    let address = found.iter().find(|a| a.to_lowercase().contains("complete")).or(found.first()).ok_or_else(not_understood)?;
    Ok(Pack { version, address: resolve(&resolve(downloads, &link), address) })
}

/// Fetches TOSEC's newest complete pack and keeps the lists for the machines Limoniter knows, in place of the TOSEC
/// lists kept before. Nothing is changed unless all of it works.
pub fn fetch_tosec(folder: &Path, downloads: &str, progress: &Progress) -> Answer<Added> {
    progress.begin(Stage::Starting, 0);
    let pack = newest_pack(downloads)?;
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", folder.display()))?;
    let zip_path = folder.join("tosec-pack.zip");
    crate::zxdb_import::fetch_to_file(&pack.address, &zip_path, MOST_PACK, progress)?;
    let result = (|| {
        let db = open_for_writing(folder)?;
        let zip = crate::media::FileSource::open(&zip_path).and_then(|source| crate::media::zip::Zip::open(std::sync::Arc::new(source)))?;
        progress.begin(Stage::Converting, 1000);
        let mut importer = Importer::begin(&db, &format!("TOSEC {}", pack.version), Some("TOSEC"))?;
        add_from_zip(&mut importer, &zip, "TOSEC", &|n| n.starts_with("TOSEC/") || n.starts_with("TOSEC-ISO/"), progress, 0, 1000, 0)?;
        progress.begin(Stage::Indexing, 0);
        let added = importer.finish()?;
        db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('tosec_version', ?1)", [&pack.version]).map_err(problem)?;
        db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('tosec_checked', ?1)", [now().to_string()]).map_err(problem)?;
        Ok(added)
    })();
    let _ = std::fs::remove_file(&zip_path);
    result
}

fn meta(db: &Connection, key: &str) -> Option<String> {
    db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
}

/// Asks TOSEC's downloads page, when it's due (the lists are here, TOSEC's among them, and the page was last asked
/// more than a month ago), whether there's a newer pack: its version, if so. The asking is remembered.
pub fn check_tosec(folder: &Path, downloads: &str, now: u64) -> Answer<Option<String>> {
    let path = database_path(folder);
    if !path.is_file() {
        return Ok(None);
    }
    let db = Connection::open(&path).map_err(problem)?;
    let Some(here) = meta(&db, "tosec_version") else { return Ok(None) };
    let checked: u64 = meta(&db, "tosec_checked").and_then(|c| c.parse().ok()).unwrap_or(0);
    if now.saturating_sub(checked) < CHECK_EVERY {
        return Ok(None);
    }
    let newest = newest_pack(downloads);
    db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('tosec_checked', ?1)", [now.to_string()]).map_err(problem)?;
    let newest = newest?;
    Ok((newest.version > here).then_some(newest.version))
}

// ---------- Asking ----------

fn machine_ids(text: &str) -> Vec<&'static str> {
    text.split(',').filter_map(crate::running::Machine::from_id).map(crate::running::Machine::id).collect()
}

/// What each ending of a file name says the file is: the one table that both `kind_of` and the endings a search of
/// the person's own folders looks for (`known_endings`) are made from.
const ENDINGS: &[(FileKind, &[&str])] = &[
    (FileKind::Tape, &["tap", "tzx", "cdt", "csw", "cas", "t64", "uef", "wav", "mp3", "ct", "tape"]),
    (FileKind::Snapshot, &["z80", "sna", "szx", "sav", "vsf"]),
    (
        FileKind::Disk,
        &["d64", "d71", "d81", "g64", "adf", "dsk", "st", "msa", "stx", "ssd", "dsd", "atr", "xfd", "vdk", "ipf", "scp", "img", "mgt", "trd", "do", "po", "2mg", "fdi", "hfe", "dms"],
    ),
    (FileKind::Cartridge, &["rom", "crt", "cpr", "nes", "gb", "gbc", "gba", "sms", "gg", "md", "gen", "smd", "a26", "a78", "col", "vec", "sg", "sfc", "smc", "bin", "prg"]),
    (FileKind::Archive, &["zip", "arc", "lnx", "lha", "lzh"]),
];

fn kind_of(name: &str) -> FileKind {
    let ending = name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    ENDINGS.iter().find(|(_, endings)| endings.contains(&ending.as_str())).map_or(FileKind::Other, |(kind, _)| *kind)
}

/// Every ending that names a program of an old machine, as the table above has them.
pub fn known_endings() -> impl Iterator<Item = &'static str> {
    ENDINGS.iter().flat_map(|(_, endings)| endings.iter().copied())
}

/// What a name's ending says the file is, for the files of the person's own collection.
pub fn kind_of_name(name: &str) -> FileKind {
    kind_of(name)
}

/// The checksum lists as one of the catalogue's sources. Each question opens the database for itself, so nothing is
/// held open while a list is being added.
pub struct DatSource {
    folder: PathBuf,
    /// TOSEC's downloads page (the tests point this at a file).
    downloads: String,
}

impl DatSource {
    pub fn new(folder: PathBuf) -> DatSource {
        DatSource::with_address(folder, TOSEC_DOWNLOADS)
    }

    pub fn with_address(folder: PathBuf, downloads: &str) -> DatSource {
        DatSource { folder, downloads: downloads.to_string() }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn open(&self) -> Answer<Connection> {
        let path = database_path(&self.folder);
        if !path.is_file() {
            return Err(crate::i18n::tr("No checksum lists have been added yet.").to_string());
        }
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(problem)?;
        if meta(&db, "format").as_deref() != Some(FORMAT) {
            return Err(crate::i18n::tr("The checksum lists were kept differently; please add them again.").to_string());
        }
        Ok(db)
    }

    /// Every list kept, for the credit and for showing what's there.
    pub fn lists(&self) -> Answer<Vec<ListInfo>> {
        let db = self.open()?;
        let mut statement = db.prepare("SELECT name, family, version, author, homepage, games, files, machines FROM lists ORDER BY family, name").map_err(problem)?;
        let rows = statement
            .query_map([], |r| {
                Ok(ListInfo {
                    name: r.get(0)?,
                    family: r.get(1)?,
                    version: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    author: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    homepage: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    games: r.get::<_, i64>(5)?.max(0) as u64,
                    files: r.get::<_, i64>(6)?.max(0) as u64,
                    machines: machine_ids(&r.get::<_, String>(7)?),
                })
            })
            .map_err(problem)?;
        rows.collect::<Result<_, _>>().map_err(problem)
    }

    /// The endings the lists' own file names have (lower case, as they come), for finding the same kinds of files in
    /// the person's folders. Empty when no list has been added.
    pub fn file_endings(&self) -> Vec<String> {
        let Ok(db) = self.open() else { return Vec::new() };
        let Ok(mut statement) = db.prepare("SELECT DISTINCT lower(substr(name, length(rtrim(name, replace(name, '.', ''))) + 1)) FROM files WHERE name LIKE '%.%'") else { return Vec::new() };
        let Ok(rows) = statement.query_map([], |r| r.get::<_, String>(0)) else { return Vec::new() };
        rows.flatten().filter(|e| !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric())).collect()
    }

    fn hit(&self, row: &rusqlite::Row, why: Why, score: i64) -> rusqlite::Result<Hit> {
        let flags: Option<String> = row.get(5)?;
        let list: String = row.get(7)?;
        let family: String = row.get(8)?;
        Ok(Hit {
            source: SOURCE_ID,
            id: row.get(0)?,
            title: row.get(1)?,
            year: row.get::<_, Option<i64>>(2)?.map(|y| y as i32),
            publisher: row.get(3)?,
            machine: Some(list.clone()),
            machines: machine_ids(&row.get::<_, String>(4)?),
            genre: row.get(9)?,
            availability: availability(&family, &list, flags.as_deref()),
            screen: None,
            why,
            score,
        })
    }
}

/// What a list holds of a program, in the source's words: its name and what's said of this dump. A list holds no
/// file, so nothing can be fetched.
fn availability(family: &str, list: &str, flags: Option<&str>) -> Availability {
    let mut text = crate::i18n::tf!("In the {family} list {list}");
    if let Some(flags) = flags {
        text.push_str(": ");
        text.push_str(flags);
    }
    Availability { status: Status::Unknown, text }
}

/// A list kept, for showing what's there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListInfo {
    pub name: String,
    pub family: String,
    pub version: String,
    pub author: String,
    pub homepage: String,
    pub games: u64,
    pub files: u64,
    pub machines: Vec<&'static str>,
}

const HIT_COLUMNS: &str = "g.id, g.title, g.year, g.publisher, g.machines, g.flags, g.bad, l.name, l.family, l.category";

impl crate::catalogue::Source for DatSource {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn credit(&self) -> String {
        let families: Vec<String> = self.lists().map(|lists| {
            let mut families: Vec<String> = Vec::new();
            for list in lists {
                if !families.contains(&list.family) {
                    families.push(list.family);
                }
            }
            families
        }).unwrap_or_default();
        if families.is_empty() {
            crate::i18n::tr("From checksum lists (TOSEC, No-Intro and others)").to_string()
        } else {
            crate::i18n::tf!("From checksum lists by {}", families.join(", "))
        }
    }

    fn machines(&self) -> &'static [&'static str] {
        MACHINES
    }

    fn installed(&self) -> bool {
        self.open().is_ok_and(|db| db.query_row("SELECT EXISTS (SELECT 1 FROM lists)", [], |r| r.get::<_, bool>(0)).unwrap_or(false))
    }

    /// Fetches TOSEC's newest pack (about 100 MB).
    fn fetch_or_update(&self, progress: &Progress) -> Answer<()> {
        fetch_tosec(&self.folder, &self.downloads, progress).map(|_| ())
    }

    fn check_for_update(&self) -> Answer<Option<String>> {
        check_tosec(&self.folder, &self.downloads, now())
    }

    fn about(&self) -> Option<String> {
        let lists = self.lists().ok()?;
        let games: u64 = lists.iter().map(|l| l.games).sum();
        Some(crate::i18n::tf!("{} lists, {} games", lists.len(), games))
    }

    fn genres(&self) -> Answer<Vec<String>> {
        let db = self.open()?;
        let mut statement = db.prepare("SELECT DISTINCT category FROM lists WHERE category IS NOT NULL ORDER BY category").map_err(problem)?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0)).map_err(problem)?;
        rows.collect::<Result<_, _>>().map_err(problem)
    }

    fn search(&self, query: &Query) -> Answer<Vec<Hit>> {
        // Lists hold no authors' reviews, magazines or availability: only those that say nothing of that can match.
        if query.type_ins_only || (!query.status.is_empty() && !query.status.contains(&Status::Unknown)) {
            return Ok(Vec::new());
        }
        let db = self.open()?;
        let most = if query.most == 0 { MOST_HITS } else { query.most.min(5000) };
        let words = crate::zxdb::words(&query.text);
        let fts = meta(&db, "search").as_deref() == Some("fts5");
        let mut from = String::from("FROM games g JOIN lists l ON l.id = g.list_id");
        let mut conditions: Vec<String> = Vec::new();
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        if !words.is_empty() {
            if fts {
                from = "FROM games_fts f JOIN games g ON g.id = f.rowid JOIN lists l ON l.id = g.list_id".to_string();
                values.push(words.iter().map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ").into());
                conditions.push(format!("games_fts MATCH ?{}", values.len()));
            } else {
                for word in &words {
                    values.push(format!("%{}%", word.replace(['%', '_'], "")).into());
                    conditions.push(format!("lower(g.title || ' ' || ifnull(g.publisher, '')) LIKE ?{}", values.len()));
                }
            }
        }
        if let Some(machine) = &query.machine {
            values.push(format!("%,{machine},%").into());
            conditions.push(format!("g.machines LIKE ?{}", values.len()));
        }
        if let Some(genre) = &query.genre {
            values.push(format!("{}%", genre.replace('%', "")).into());
            conditions.push(format!("l.category LIKE ?{}", values.len()));
        }
        if let Some((from_year, to_year)) = query.years {
            values.push(i64::from(from_year).into());
            values.push(i64::from(to_year).into());
            conditions.push(format!("g.year BETWEEN ?{} AND ?{}", values.len() - 1, values.len()));
        }
        if words.is_empty() && conditions.is_empty() {
            // Nothing asked: nothing listed.
            return Ok(Vec::new());
        }
        let wanted = if conditions.is_empty() { String::new() } else { format!("WHERE {}", conditions.join(" AND ")) };
        let sql = format!("SELECT {HIT_COLUMNS} {from} {wanted} LIMIT 5000");
        let mut statement = db.prepare(&sql).map_err(problem)?;
        let whole = words.concat();
        let rows = statement
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                let title: String = row.get(1)?;
                let publisher: Option<String> = row.get(3)?;
                let bad: bool = row.get(6)?;
                let key = crate::zxdb::title_key(&title);
                let (score, why) = if words.is_empty() {
                    (0, Why::Listed)
                } else if key == whole {
                    (1000, Why::Title)
                } else if key.starts_with(&whole) {
                    (500, Why::Title)
                } else if words.iter().all(|w| key.contains(w.as_str())) || words.iter().all(|w| crate::zxdb::words(&title).iter().any(|t| t.starts_with(w.as_str()))) {
                    (300, Why::Title)
                } else {
                    (100, Why::Publisher(publisher.clone().unwrap_or_default()))
                };
                // Of one title's dumps, the good ones come first.
                let flagged: Option<String> = row.get(5)?;
                let score = score + if flagged.is_none() { 5 } else { 0 } - if bad { 50 } else { 0 };
                self.hit(row, why, score)
            })
            .map_err(problem)?;
        let mut hits: Vec<Hit> = rows.collect::<Result<_, _>>().map_err(problem)?;
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())).then(a.id.cmp(&b.id)));
        hits.truncate(most);
        Ok(hits)
    }

    fn entry(&self, id: i64) -> Answer<Option<Entry>> {
        let db = self.open()?;
        let row = db
            .query_row(
                "SELECT g.id, g.title, g.version, g.year, g.publisher, g.machines, g.flags, g.region, g.name, l.name, l.family, l.version, l.author, l.homepage, l.category FROM games g JOIN lists l ON l.id = g.list_id WHERE g.id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, Option<String>>(13)?,
                        r.get::<_, Option<String>>(14)?,
                    ))
                },
            )
            .optional()
            .map_err(problem)?;
        let Some((title, version, year, publisher, machines, flags, region, name, list, family, list_version, author, homepage, category)) = row else { return Ok(None) };
        let machines = machine_ids(&machines);
        let mut statement = db.prepare("SELECT id, name, size, md5 FROM files WHERE game_id = ?1 ORDER BY id").map_err(problem)?;
        let downloads: Vec<Download> = statement
            .query_map([id], |r| {
                let file_name: String = r.get(1)?;
                Ok(Download {
                    id: r.get(0)?,
                    entry: id,
                    kind: kind_of(&file_name),
                    kind_text: crate::i18n::tr("File in a checksum list").to_string(),
                    machine: Some(list.clone()),
                    size: r.get::<_, Option<i64>>(2)?.map(|s| s as u64),
                    md5: r.get(3)?,
                    link: file_name.clone(),
                    url: None,
                    name: file_name,
                    fetchable: false,
                    refused: Some(crate::i18n::tr("A checksum list names files but holds none.").to_string()),
                    release: 0,
                    year: year.map(|y| y as i32),
                    demo: false,
                    border: None,
                    comments: None,
                })
            })
            .map_err(problem)?
            .collect::<Result<_, _>>()
            .map_err(problem)?;
        let mut notes = Vec::new();
        notes.push(Note { kind: crate::i18n::tr("List").to_string(), text: [Some(list.clone()), list_version.map(|v| crate::i18n::tf!("version {v}")), author.filter(|a| !a.is_empty()).map(|a| crate::i18n::tf!("by {a}")), homepage.filter(|h| !h.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(", ") });
        if let Some(flags) = &flags {
            notes.push(Note { kind: crate::i18n::tr("This dump").to_string(), text: flags.clone() });
        }
        if let Some(region) = region {
            notes.push(Note { kind: crate::i18n::tr("Region").to_string(), text: region });
        }
        notes.push(Note { kind: crate::i18n::tr("Name in the list").to_string(), text: name });
        let releases = vec![Release { number: 0, year: year.map(|y| y as i32), month: None, day: None, publishers: publisher.map(|name| LabelRef { id: 0, name }).into_iter().collect(), price: None }];
        Ok(Some(Entry {
            source: SOURCE_ID,
            id,
            title: format!("{title}{}", version.map(|v| format!(" {v}")).unwrap_or_default()),
            machine: Some(list.clone()),
            machines,
            year: year.map(|y| y as i32),
            genre: category,
            players: None,
            language: None,
            availability: availability(&family, &list, flags.as_deref()),
            authors: Vec::<crate::catalogue::Credit>::new(),
            releases,
            aliases: Vec::new(),
            downloads,
            references: Vec::new(),
            relations: Vec::new(),
            remakes: Vec::new(),
            notes,
        }))
    }

    /// A list names publishers but keeps nothing about them.
    fn label(&self, _id: i64) -> Answer<Option<Label>> {
        Ok(None)
    }

    fn recognise(&self, bytes: &[u8], _name: &str) -> Answer<Vec<Hit>> {
        let db = self.open()?;
        let crc = crate::dev_hash::crc32(bytes);
        let size = bytes.len() as i64;
        let mut found: Vec<(i64, Option<String>, Option<String>)> = Vec::new();
        {
            let mut statement = db.prepare_cached("SELECT game_id, md5, sha1 FROM files WHERE crc = ?1 AND size = ?2 LIMIT 200").map_err(problem)?;
            for row in statement.query_map(params![i64::from(crc), size], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(problem)? {
                found.push(row.map_err(problem)?);
            }
        }
        // The stronger checksums confirm a match, and are the way into the lists that have no CRC.
        let (mut md5, mut sha1) = (None::<String>, None::<String>);
        let mut md5_of = || md5.get_or_insert_with(|| crate::dev_hash::hash(crate::dev_hash::Kind::Md5, bytes)).clone();
        let mut sha1_of = || sha1.get_or_insert_with(|| crate::dev_hash::hash(crate::dev_hash::Kind::Sha1, bytes)).clone();
        let mut confirmed: Vec<i64> = Vec::new();
        for (game, their_md5, their_sha1) in found {
            let agrees = match (&their_sha1, &their_md5) {
                (Some(s), _) => *s == sha1_of(),
                (None, Some(m)) => *m == md5_of(),
                (None, None) => true,
            };
            if agrees && !confirmed.contains(&game) {
                confirmed.push(game);
            }
        }
        if confirmed.is_empty() {
            for (column, value) in [("sha1", sha1_of()), ("md5", md5_of())] {
                let mut statement = db.prepare_cached(&format!("SELECT game_id FROM files WHERE crc IS NULL AND {column} = ?1 LIMIT 200")).map_err(problem)?;
                for row in statement.query_map([value], |r| r.get::<_, i64>(0)).map_err(problem)? {
                    let game = row.map_err(problem)?;
                    if !confirmed.contains(&game) {
                        confirmed.push(game);
                    }
                }
            }
        }
        let mut hits = Vec::new();
        for game in confirmed {
            let hit = db
                .query_row(&format!("SELECT {HIT_COLUMNS} FROM games g JOIN lists l ON l.id = g.list_id WHERE g.id = ?1"), [game], |row| self.hit(row, Why::Checksum, 1000))
                .optional()
                .map_err(problem)?;
            hits.extend(hit);
        }
        // The dumps without a flag against them first.
        hits.sort_by_key(|h| h.availability.text.contains(": "));
        Ok(hits)
    }

    fn fetch_file(&self, _download: &Download, _progress: &Progress) -> Answer<PathBuf> {
        Err(crate::i18n::tr("A checksum list names files but holds none.").to_string())
    }
}

#[cfg(test)]
#[path = "catalogue_dat_tests.rs"]
mod tests;

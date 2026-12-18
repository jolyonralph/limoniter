//! The languages' files, which aren't in the program: each is a table (see `i18n`) kept in `lang` in Limoniter's data
//! folder, fetched from limoniter.com when its language is chosen and looked at again once a day. They're made and
//! published by themselves (the `lang` folder beside `src`, and web/tools/make-lang.py), so a new language or a better
//! word needs no new Limoniter. English is in the program, and is what's shown until a file has come.
//!
//! The site's list, `languages.json`, has each language's code, its own name for itself, and its file's SHA-256, which
//! says whether the one here is the newest and whether it came whole. The list is kept beside the files, so a language
//! added to the site is offered here too.
//!
//! `LIMONITER_LANG_FOLDER` names a folder to read the tables from instead, for someone translating: nothing is fetched.

use crate::i18n::{tf, tr};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const SITE: &str = "https://limoniter.com/lang/";
const LIST: &str = "languages.json";
/// A table is under 2 MB today.
const MOST_BYTES: u64 = 32 << 20;
/// How old the list may be before it's asked for again.
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long after a failure it's tried again by itself.
const TRY_AGAIN: Duration = Duration::from_secs(10 * 60);

/// A language on the site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub code: String,
    pub name: String,
    sha256: String,
}

/// How a language's file is coming along, for the row in Settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Fetching,
    Failed(String),
}

struct State {
    status: Status,
    /// The list of languages is open in Settings, so it should be the newest.
    looked_at: bool,
    not_before: Option<Instant>,
    /// Something has come since the app last looked.
    arrived: bool,
}

static STATE: Mutex<State> = Mutex::new(State { status: Status::Idle, looked_at: false, not_before: None, arrived: false });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn translators_folder() -> Option<PathBuf> {
    std::env::var_os("LIMONITER_LANG_FOLDER").map(PathBuf::from)
}

fn folder() -> Option<PathBuf> {
    translators_folder().or_else(|| crate::settings::data_folder().map(|f| f.join("lang")))
}

/// Whether a code is the shape of one (`fr`, `pt-br`), and so safe as a file's name.
pub fn is_code(code: &str) -> bool {
    (2..=12).contains(&code.len()) && code.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// The site's list read; a language whose entry makes no sense is left out.
pub fn read_list(text: &str) -> Vec<Listed> {
    let json: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let entry = |l: &serde_json::Value| {
        let (code, name, sha256) = (l["code"].as_str()?, l["name"].as_str()?.trim(), l["sha256"].as_str()?);
        let good = is_code(code) && code != "en" && (1..=40).contains(&name.chars().count()) && !name.chars().any(char::is_control) && sha256.len() == 64;
        good.then(|| Listed { code: code.into(), name: name.into(), sha256: sha256.to_ascii_lowercase() })
    };
    json["languages"].as_array().map(|all| all.iter().filter_map(entry).collect()).unwrap_or_default()
}

/// The languages the last list fetched had.
pub fn listed() -> Vec<Listed> {
    folder().and_then(|f| std::fs::read_to_string(f.join(LIST)).ok()).map(|text| read_list(&text)).unwrap_or_default()
}

/// A language's table, if its file is here.
pub fn table(code: &str) -> Option<String> {
    if !is_code(code) {
        return None;
    }
    std::fs::read_to_string(folder()?.join(format!("{code}.tsv"))).ok()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Written beside itself first and then put in place, so a file is never half there.
fn put(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path)).map_err(|e| tf!("{} couldn't be saved: {e}", path.display()))
}

/// Fetches the list, and the file for `code` (nothing for English) if the one here isn't the list's.
fn bring(code: &str, folder: &Path, get: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| tf!("{} couldn't be made: {e}", folder.display()))?;
    let list = get(LIST)?;
    let languages = read_list(&String::from_utf8_lossy(&list));
    if languages.is_empty() {
        return Err(tr("The list of languages wasn't what was expected.").into());
    }
    if let Some(language) = languages.iter().find(|l| l.code == code) {
        let path = folder.join(format!("{code}.tsv"));
        if std::fs::read(&path).map(|b| sha256(&b)).ok().as_ref() != Some(&language.sha256) {
            let bytes = get(&format!("{code}.tsv"))?;
            if sha256(&bytes) != language.sha256 || std::str::from_utf8(&bytes).is_err() {
                return Err(tf!("The file for {} didn't come whole.", language.name));
            }
            put(&path, &bytes)?;
        }
    } else if code != "en" && !folder.join(format!("{code}.tsv")).is_file() {
        return Err(tr("This language isn't on limoniter.com at the moment.").into());
    }
    // Last, as its date says when all this was last done.
    put(&folder.join(LIST), &list)
}

fn from_site(name: &str) -> Result<Vec<u8>, String> {
    let response = ureq::get(format!("{SITE}{name}")).header("User-Agent", "Limoniter").call().map_err(|e| tf!("limoniter.com couldn't be asked: {e}"))?;
    response.into_body().with_config().limit(MOST_BYTES).read_to_vec().map_err(|e| tf!("limoniter.com's answer couldn't be read: {e}"))
}

/// Whether it's time to ask the site: for a file that isn't here, or a list that's missing or a day old, when a
/// language is in use and updates are looked for, or the languages are being chosen from.
fn wanted(code: &str, has_file: bool, list_age: Option<Duration>, updates: bool, looked_at: bool) -> bool {
    let stale = list_age.is_none_or(|age| age >= A_DAY);
    (code != "en" && !has_file) || (stale && (looked_at || (updates && code != "en")))
}

/// Each frame: starts a fetch if one's wanted. True when something has come, and the words should be read again.
pub fn poll(code: &str, updates: bool, ctx: &eframe::egui::Context) -> bool {
    let mut now = state();
    if std::mem::take(&mut now.arrived) {
        return true;
    }
    // English with nobody choosing needs nothing, and is most frames.
    if now.status == Status::Fetching || (code == "en" && !now.looked_at) || now.not_before.is_some_and(|t| Instant::now() < t) || translators_folder().is_some() {
        return false;
    }
    let Some(folder) = folder() else { return false };
    let age = std::fs::metadata(folder.join(LIST)).and_then(|m| m.modified()).ok().map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
    let want = wanted(code, folder.join(format!("{code}.tsv")).is_file(), age, updates, now.looked_at);
    now.looked_at = false;
    if !want {
        // Asked of the disk again in a minute, not each frame, unless another language is chosen.
        now.not_before = Some(Instant::now() + Duration::from_secs(60));
        return false;
    }
    now.status = Status::Fetching;
    drop(now);
    let (code, ctx) = (code.to_string(), ctx.clone());
    std::thread::spawn(move || {
        let result = bring(&code, &folder, &from_site);
        let mut now = state();
        now.arrived = result.is_ok();
        (now.status, now.not_before) = match result {
            Ok(()) => (Status::Idle, None),
            Err(problem) => (Status::Failed(problem), Some(Instant::now() + TRY_AGAIN)),
        };
        drop(now);
        ctx.request_repaint();
    });
    false
}

pub fn status() -> Status {
    state().status.clone()
}

/// The languages are being chosen from.
pub fn look_at_list() {
    let mut now = state();
    now.looked_at = true;
    // Not held up by the minute's wait, only by one after a failure.
    if now.status == Status::Idle {
        now.not_before = None;
    }
}

/// Another language was chosen, or Try again pressed: what's wanted is looked at now.
pub fn look_again() {
    let mut now = state();
    if now.status != Status::Fetching {
        now.status = Status::Idle;
        now.not_before = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(languages: &[(&str, &str, &str)]) -> String {
        let all: Vec<_> = languages.iter().map(|(code, name, table)| serde_json::json!({ "code": code, "name": name, "sha256": sha256(table.as_bytes()) })).collect();
        serde_json::json!({ "languages": all }).to_string()
    }

    #[test]
    fn a_list_is_read_and_what_makes_no_sense_left_out() {
        let text = list(&[("fr", "Fran\u{E7}ais", "a"), ("pt-br", "Portugu\u{EA}s", "b"), ("../x", "Bad", "c"), ("en", "English", "d"), ("de", "", "e")]);
        assert_eq!(read_list(&text).iter().map(|l| l.code.as_str()).collect::<Vec<_>>(), ["fr", "pt-br"]);
        assert!(read_list("<html>").is_empty());
    }

    #[test]
    fn a_language_is_fetched_once_and_again_when_it_changes() {
        let folder = std::env::temp_dir().join(format!("limoniter-lang-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let asked = std::cell::RefCell::new(Vec::new());
        let site = |listed: &'static str, table: &'static str| {
            let asked = &asked;
            move |name: &str| {
                asked.borrow_mut().push(name.to_string());
                Ok(if name == LIST { list(&[("fr", "Fran\u{E7}ais", listed)]).into_bytes() } else { table.as_bytes().to_vec() })
            }
        };
        bring("fr", &folder, &site("Open\tOuvrir\n", "Open\tOuvrir\n")).unwrap();
        bring("fr", &folder, &site("Open\tOuvrir\n", "Open\tOuvrir\n")).unwrap();
        assert_eq!(asked.take(), [LIST, "fr.tsv", LIST], "the same file isn't fetched twice");
        // One that came damaged leaves the old one, and the old list, alone.
        assert!(bring("fr", &folder, &site("Open\tOuvrez\n", "Open\tOuv")).is_err());
        assert_eq!(std::fs::read_to_string(folder.join("fr.tsv")).unwrap(), "Open\tOuvrir\n");
        bring("fr", &folder, &site("Open\tOuvrez\n", "Open\tOuvrez\n")).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("fr.tsv")).unwrap(), "Open\tOuvrez\n");
        // In English only the list is asked for; one the site hasn't got is said.
        asked.take();
        bring("en", &folder, &site("x", "x")).unwrap();
        assert_eq!(asked.take(), [LIST]);
        assert!(bring("xx", &folder, &site("x", "x")).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_site_is_asked_only_when_theres_need() {
        let (new, old) = (Some(Duration::from_secs(60)), Some(A_DAY));
        assert!(!wanted("en", false, None, true, false), "English asks for nothing by itself");
        assert!(wanted("en", false, None, true, true), "but the list is fetched to be chosen from");
        assert!(wanted("fr", false, new, false, false), "a language chosen is fetched, whatever the setting");
        assert!(wanted("fr", true, old, true, false) && !wanted("fr", true, old, false, false), "and looked at again only if updates are");
        assert!(!wanted("fr", true, new, true, true));
    }
    /// After the site's published: `cargo test --release -- --ignored limoniter_com_has_every_language`.
    #[test]
    #[ignore = "asks limoniter.com"]
    fn limoniter_com_has_every_language() {
        let folder = std::env::temp_dir().join(format!("limoniter-lang-site-{}", std::process::id()));
        bring("en", &folder, &from_site).unwrap();
        for language in read_list(&std::fs::read_to_string(folder.join(LIST)).unwrap()) {
            bring(&language.code, &folder, &from_site).unwrap();
            let words = crate::i18n::read_table(&std::fs::read_to_string(folder.join(format!("{}.tsv", language.code))).unwrap());
            assert!(!words.is_empty(), "{}", language.name);
            eprintln!("{}: {} pieces", language.name, words.len());
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

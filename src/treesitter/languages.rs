//! The grammars Limoniter carries, each loaded once on first use from its table file in `data/treesitter/`, with
//! its external scanner and its queries.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::language::Language;
use super::scanners::ExternalScanner;

/// A grammar Limoniter carries.
pub struct GrammarInfo {
    /// The name Tree-sitter gives the language (`rust`, `tsx`…).
    pub name: &'static str,
    tables: &'static [u8],
    scanner: Option<fn() -> Box<dyn ExternalScanner>>,
}

macro_rules! grammar {
    ($name:literal, $scanner:expr) => {
        GrammarInfo {
            name: $name,
            tables: include_bytes!(concat!("../../data/treesitter/", $name, ".bin")),
            scanner: $scanner,
        }
    };
}

/// Every grammar, in the order they're listed.
pub fn all() -> &'static [GrammarInfo] {
    static ALL: OnceLock<Vec<GrammarInfo>> = OnceLock::new();
    ALL.get_or_init(|| {
        use super::scanners::{bash, cpp, css, html, javascript, php, python, rust, typescript};
        vec![
            grammar!("json", None),
            grammar!("rust", Some(rust::new)),
            grammar!("c", None),
            grammar!("cpp", Some(cpp::new)),
            grammar!("python", Some(python::new)),
            grammar!("javascript", Some(javascript::new)),
            grammar!("typescript", Some(typescript::new)),
            grammar!("tsx", Some(typescript::new)),
            grammar!("go", None),
            grammar!("java", None),
            grammar!("bash", Some(bash::new)),
            grammar!("php", Some(php::new)),
            grammar!("html", Some(html::new)),
            grammar!("css", Some(css::new)),
        ]
    })
}

/// The grammar named `name`, loaded (once) and kept for the life of the program.
pub fn get(name: &str) -> Option<&'static Language> {
    static LOADED: OnceLock<Mutex<HashMap<&'static str, &'static Language>>> = OnceLock::new();
    let info = all().iter().find(|g| g.name == name)?;
    let mut loaded = LOADED.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(language) = loaded.get(info.name) {
        return Some(language);
    }
    let mut language = Language::load(info.tables).ok()?;
    language.scanner = info.scanner;
    let language: &'static Language = Box::leak(Box::new(language));
    loaded.insert(info.name, language);
    Some(language)
}

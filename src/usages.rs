//! Finding what uses a file or a folder: every place in the project that names it so that its tool would land on
//! it. Each kind of reference is worked out the way its own tool does it (an import from the file it's in, a
//! `#include` from that file's folder and then the include folders, an `INCBIN` through the `INCDIR`s), and only
//! those that land on the file, or inside the folder, are listed as usages. Where the file's name turns up in text
//! that doesn't land on it, that is listed apart as a possible match.
//!
//! The work is done on background threads over the project's files, reading only files whose kind could hold a
//! reference, and (for one file) skipping at once any file whose text doesn't hold the file's name.

use crate::find_files::Hit;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Stops listing at this many, because more can't usefully be read.
pub const MOST_USAGES: usize = 10_000;
const MOST_POSSIBLE: usize = 3_000;
/// Files bigger than this aren't read: they're data, or generated, and not where anyone writes an include.
const MOST_BYTES: u64 = 2 * 1024 * 1024;
/// A line longer than this is minified or generated, and isn't read.
const MOST_LINE: usize = 2_000;

/// One place that uses (or may use) what was asked about.
#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub hit: Hit,
    /// The file it lands on, for a usage of a folder (which of its files it is). None for a possible match.
    pub to: Option<PathBuf>,
}

/// What to look for, and where.
pub struct Ask {
    pub target: PathBuf,
    pub folder: bool,
    /// The project's folder, which root-relative paths and include folders are from.
    pub root: PathBuf,
    /// The files to read. When empty, `walk` is listed instead.
    pub files: Vec<PathBuf>,
    pub walk: bool,
    /// Include folders the project doesn't say but Limoniter knows, such as the Amiga NDK's.
    pub include_dirs: Vec<PathBuf>,
}

#[derive(Default)]
pub struct UsagesJob {
    pub resolved: Mutex<Vec<Usage>>,
    pub possible: Mutex<Vec<Usage>>,
    pub total: AtomicUsize,
    pub done: AtomicUsize,
    pub finished: AtomicBool,
    pub cancel: AtomicBool,
    pub truncated: AtomicBool,
}

/// The kinds of reference a file can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Js,
    Python,
    Rust,
    C,
    Php,
    Twig,
    Blade,
    Css,
    Html,
    Markdown,
    Asm,
}

fn kinds_of(path: &Path) -> Vec<Kind> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name.ends_with(".blade.php") {
        return vec![Kind::Blade, Kind::Php, Kind::Html];
    }
    match name.rsplit_once('.').map_or("", |(_, e)| e) {
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => vec![Kind::Js],
        "vue" | "svelte" | "astro" => vec![Kind::Js, Kind::Html],
        "py" | "pyw" | "pyi" => vec![Kind::Python],
        "rs" => vec![Kind::Rust],
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "inl" | "ipp" | "m" | "mm" | "ino" | "cu" | "cuh" => vec![Kind::C],
        "php" | "phtml" => vec![Kind::Php, Kind::Html],
        "twig" => vec![Kind::Twig, Kind::Html],
        "css" | "scss" | "sass" | "less" => vec![Kind::Css],
        "html" | "htm" | "xhtml" | "svg" => vec![Kind::Html],
        "md" | "markdown" | "mdx" => vec![Kind::Markdown, Kind::Html],
        "inc" => vec![Kind::Asm, Kind::Php],
        "asm" | "s" | "a" | "i" | "z80" | "a80" | "a65" | "s65" | "65s" | "m65" | "tas" | "68k" | "x68" | "mac" | "lib" | "6502" | "src" | "sjasm" | "z8s" | "dasm" | "ca65" | "vasm" => vec![Kind::Asm],
        _ => Vec::new(),
    }
}

/// Files that can't hold a reference worth resolving but whose text may name a file: build files, settings, scripts.
fn is_text_name(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(name.as_str(), "makefile" | "gnumakefile" | "cmakelists.txt" | "dockerfile" | "justfile" | "build" | "readme" | "license") {
        return true;
    }
    matches!(
        name.rsplit_once('.').map_or("", |(_, e)| e),
        "txt" | "json" | "jsonc" | "toml" | "yml" | "yaml" | "xml" | "ini" | "cfg" | "conf" | "cmake" | "mk" | "make" | "gradle" | "sh" | "bash" | "zsh" | "bat" | "cmd" | "ps1" | "lua" | "rb" | "go" | "java" | "kt" | "cs" | "swift" | "dart" | "pl" | "pm" | "r" | "sql" | "vb" | "bas" | "tex" | "rst" | "adoc" | "limproj" | "sln" | "csproj" | "vcxproj" | "pro" | "pri" | "dsp" | "cbp" | "lst" | "prg" | "i65" | "def"
    )
}

/// Whether a file is read at all.
fn is_read(path: &Path) -> bool {
    !kinds_of(path).is_empty() || is_text_name(path)
}

/// A path with its `.` and `..` worked out, so paths made different ways can be compared.
fn norm(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn same(a: &Path, b: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

fn under(path: &Path, folder: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) { PathBuf::from(path.to_string_lossy().to_lowercase()).starts_with(PathBuf::from(folder.to_string_lossy().to_lowercase())) } else { path.starts_with(folder) }
}

/// One reference found in a line: where its path is written, and the places its tool looks, in order.
struct Found {
    start: usize,
    end: usize,
    cands: Vec<PathBuf>,
    /// Whether a folder counts as what's found, as for INCDIR and links in Markdown.
    dir_ok: bool,
}

#[derive(Default)]
struct FileState {
    /// A `#[path = "…"]` on the line before a Rust `mod`.
    rust_path: Option<String>,
}

/// A tsconfig.json's (or jsconfig.json's) `baseUrl` and `paths`.
struct TsConfig {
    dir: PathBuf,
    base_url: Option<PathBuf>,
    paths: Vec<(String, Vec<String>)>,
}

/// Composer's PSR-4 map: a namespace prefix, and the folders it's in.
struct Composer {
    psr4: Vec<(String, Vec<PathBuf>)>,
}

struct Ctx {
    target: PathBuf,
    folder: bool,
    root: PathBuf,
    /// Finds (in lower case text) where the file's name is written, or for a folder its name and its files' names,
    /// in text that doesn't land on it. None when there's nothing to look for.
    names: Option<Regex>,
    /// Words one of which a file must hold to use the file at all: its name without an ending, and for index files
    /// the folder's name too (`import "./widgets"` lands on widgets/index.ts).
    needles: Vec<String>,
    c_dirs: Vec<PathBuf>,
    asm_dirs: Vec<PathBuf>,
    ts: Mutex<HashMap<PathBuf, Option<Arc<TsConfig>>>>,
    composer: Mutex<HashMap<PathBuf, Option<Arc<Composer>>>>,
}

impl Ctx {
    fn is_target(&self, c: &Path) -> bool {
        if self.folder { under(c, &self.target) } else { same(c, &self.target) }
    }

    /// The file a reference lands on, if it's the target (or inside it): the first place its tool looks that holds
    /// anything, if that's it.
    fn lands(&self, cands: &[PathBuf], dir_ok: bool) -> Option<PathBuf> {
        let cands: Vec<PathBuf> = cands.iter().map(|c| norm(c)).collect();
        if !cands.iter().any(|c| self.is_target(c)) {
            return None;
        }
        for c in cands {
            let there = c.is_file() || (dir_ok && c.is_dir());
            if self.is_target(&c) {
                return there.then_some(c);
            }
            if there {
                return None;
            }
        }
        None
    }

    fn tsconfig(&self, dir: &Path) -> Option<Arc<TsConfig>> {
        if let Some(known) = self.ts.lock().unwrap().get(dir) {
            return known.clone();
        }
        let own = ["tsconfig.json", "jsconfig.json"].iter().map(|n| dir.join(n)).find(|p| p.is_file()).and_then(|p| read_tsconfig(&p)).map(Arc::new);
        let found = match own {
            Some(found) => Some(found),
            None if dir == self.root || dir.parent().is_none() => None,
            None => self.tsconfig(dir.parent().unwrap()),
        };
        self.ts.lock().unwrap().insert(dir.to_path_buf(), found.clone());
        found
    }

    fn composer(&self, dir: &Path) -> Option<Arc<Composer>> {
        if let Some(known) = self.composer.lock().unwrap().get(dir) {
            return known.clone();
        }
        let own = Some(dir.join("composer.json")).filter(|p| p.is_file()).and_then(|p| read_composer(&p)).map(Arc::new);
        let found = match own {
            Some(found) => Some(found),
            None if dir == self.root || dir.parent().is_none() => None,
            None => self.composer(dir.parent().unwrap()),
        };
        self.composer.lock().unwrap().insert(dir.to_path_buf(), found.clone());
        found
    }
}

/// JSON as tsconfig.json writes it: with comments and trailing commas.
fn lenient_json(text: &str) -> Option<Value> {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else {
            out.push(c);
        }
        i += 1;
    }
    static COMMAS: OnceLock<Regex> = OnceLock::new();
    let commas = COMMAS.get_or_init(|| Regex::new(r",(\s*[}\]])").unwrap());
    serde_json::from_str(&commas.replace_all(&out, "$1")).ok()
}

fn read_tsconfig(path: &Path) -> Option<TsConfig> {
    let value = lenient_json(&std::fs::read_to_string(path).ok()?)?;
    let dir = path.parent()?.to_path_buf();
    let options = value.get("compilerOptions")?;
    let base_url = options.get("baseUrl").and_then(Value::as_str).map(|b| norm(&dir.join(b)));
    let mut paths: Vec<(String, Vec<String>)> = options
        .get("paths")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default())).collect())
        .unwrap_or_default();
    // The longest prefix is the closest match, and TypeScript takes that one.
    paths.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    Some(TsConfig { dir, base_url, paths })
}

fn read_composer(path: &Path) -> Option<Composer> {
    let value: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let dir = path.parent()?;
    let mut psr4 = Vec::new();
    for section in ["autoload", "autoload-dev"] {
        let Some(map) = value.get(section).and_then(|a| a.get("psr-4")).and_then(Value::as_object) else { continue };
        for (prefix, folders) in map {
            let list: Vec<PathBuf> = match folders {
                Value::String(s) => vec![dir.join(s)],
                Value::Array(a) => a.iter().filter_map(|s| s.as_str().map(|s| dir.join(s))).collect(),
                _ => Vec::new(),
            };
            psr4.push((prefix.clone(), list));
        }
    }
    psr4.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    Some(Composer { psr4 })
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

/// Takes a `?query` or `#fragment` off a path, and the %20s out of it.
fn clean_spec(spec: &str) -> String {
    let spec = spec.split(['?', '#']).next().unwrap_or("");
    if !spec.contains('%') {
        return spec.to_string();
    }
    let bytes = spec.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(v) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A link that isn't to a file on disk: another site, an anchor, a template's placeholder.
fn is_remote(spec: &str) -> bool {
    let s = spec.trim();
    s.is_empty() || s.starts_with('#') || s.starts_with("//") || s.contains("://") || s.contains("{{") || s.contains("<?") || s.contains("${") || s.contains("{%") || (s.find(':').is_some_and(|i| i > 1 && s[..i].chars().all(|c| c.is_ascii_alphabetic())))
}

const JS_ENDINGS: [&str; 10] = ["ts", "tsx", "d.ts", "js", "jsx", "mjs", "cjs", "mts", "cts", "json"];

/// Where a JavaScript or TypeScript module path (no ending, maybe) may be: the file itself, the TypeScript file an
/// ending written as `.js` means, the path with each ending, and an index file in a folder of that name.
fn js_cands(base: &Path) -> Vec<PathBuf> {
    let mut out = vec![base.to_path_buf()];
    let name = base.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for (from, to) in [(".js", &["ts", "tsx"][..]), (".jsx", &["tsx"]), (".mjs", &["mts"]), (".cjs", &["cts"])] {
        if let Some(stem) = name.strip_suffix(from) {
            for e in to {
                out.push(base.with_file_name(format!("{stem}.{e}")));
            }
        }
    }
    for e in JS_ENDINGS.iter().chain(["vue", "svelte"].iter()) {
        out.push(PathBuf::from(format!("{}.{e}", base.display())));
    }
    for e in ["ts", "tsx", "js", "jsx", "mjs", "cjs", "vue", "svelte"] {
        out.push(base.join(format!("index.{e}")));
    }
    out
}

fn scan_js(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r#"(?:\bfrom\s*|\bimport\s*\(?\s*|\brequire\s*\(\s*)['"]([^'"\n]+)['"]"#);
    let dir = file.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    for caps in r.captures_iter(line) {
        let m = caps.get(1).unwrap();
        let spec = clean_spec(m.as_str());
        if spec.is_empty() || is_remote(&spec) {
            continue;
        }
        let mut cands = Vec::new();
        if spec.starts_with('.') {
            cands.extend(js_cands(&dir.join(&spec)));
        } else if let Some(ts) = ctx.tsconfig(dir) {
            let anchor = ts.base_url.clone().unwrap_or_else(|| ts.dir.clone());
            for (pattern, targets) in &ts.paths {
                let star = match pattern.split_once('*') {
                    Some((pre, post)) => (spec.starts_with(pre) && spec.ends_with(post) && spec.len() >= pre.len() + post.len()).then(|| spec[pre.len()..spec.len() - post.len()].to_string()),
                    None => (*pattern == spec).then(String::new),
                };
                if let Some(star) = star {
                    for target in targets {
                        cands.extend(js_cands(&anchor.join(target.replace('*', &star))));
                    }
                    break;
                }
            }
            if let Some(base) = &ts.base_url {
                cands.extend(js_cands(&base.join(&spec)));
            }
        }
        if !cands.is_empty() {
            out.push(Found { start: m.start(), end: m.end(), cands, dir_ok: false });
        }
    }
    out
}

fn py_module_cands(base: &Path, module: &str) -> Vec<PathBuf> {
    let path = base.join(module.replace('.', "/"));
    vec![PathBuf::from(format!("{}.py", path.display())), path.join("__init__.py"), PathBuf::from(format!("{}.pyi", path.display()))]
}

fn scan_python(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static IMPORT: OnceLock<Regex> = OnceLock::new();
    static FROM: OnceLock<Regex> = OnceLock::new();
    let dir = file.parent().unwrap_or(Path::new("."));
    // Where a module that isn't relative may be: beside the file, and in each folder above it up to the project's.
    let bases = || {
        let mut v: Vec<PathBuf> = Vec::new();
        for d in dir.ancestors() {
            v.push(d.to_path_buf());
            if d == ctx.root {
                break;
            }
        }
        v.push(ctx.root.join("src"));
        v
    };
    let code = line.split('#').next().unwrap_or("");
    let mut out = Vec::new();
    if let Some(caps) = re(&FROM, r"^\s*from\s+(\.*)([\w.]*)\s+import\s+(.+)$").captures(code) {
        let dots = caps.get(1).unwrap().as_str().len();
        let module = caps.get(2).unwrap();
        let bases: Vec<PathBuf> = if dots > 0 { vec![dir.ancestors().nth(dots - 1).unwrap_or(dir).to_path_buf()] } else { bases() };
        let cands_for = |m: &str| -> Vec<PathBuf> { bases.iter().flat_map(|b| py_module_cands(b, m)).collect() };
        if !module.as_str().is_empty() {
            out.push(Found { start: module.start(), end: module.end(), cands: cands_for(module.as_str()), dir_ok: false });
        }
        let names = caps.get(3).unwrap();
        let mut at = names.start();
        for part in names.as_str().split(',') {
            let word = part.trim().trim_matches(|c| c == '(' || c == ')').split_whitespace().next().unwrap_or("");
            if !word.is_empty() && word != "*" {
                let start = at + part.find(word).unwrap_or(0);
                let full = if module.as_str().is_empty() { word.to_string() } else { format!("{}.{word}", module.as_str()) };
                out.push(Found { start, end: start + word.len(), cands: cands_for(&full), dir_ok: false });
            }
            at += part.len() + 1;
        }
    } else if let Some(caps) = re(&IMPORT, r"^\s*import\s+(.+)$").captures(code) {
        let list = caps.get(1).unwrap();
        let mut at = list.start();
        let bases = bases();
        for part in list.as_str().split(',') {
            let word = part.split_whitespace().next().unwrap_or("");
            if !word.is_empty() {
                let start = at + part.find(word).unwrap_or(0);
                let pieces: Vec<&str> = word.split('.').collect();
                // Importing a.b.c loads a and a.b too, so a usage of a package's __init__ is found by them.
                for n in 1..=pieces.len() {
                    let module = pieces[..n].join(".");
                    out.push(Found { start, end: start + word.len(), cands: bases.iter().flat_map(|b| py_module_cands(b, &module)).collect(), dir_ok: false });
                }
            }
            at += part.len() + 1;
        }
    }
    out
}

fn manifest_dir(file: &Path) -> Option<PathBuf> {
    file.ancestors().skip(1).find(|d| d.join("Cargo.toml").is_file()).map(Path::to_path_buf)
}

fn scan_rust(_ctx: &Ctx, file: &Path, line: &str, state: &mut FileState) -> Vec<Found> {
    static MOD: OnceLock<Regex> = OnceLock::new();
    static ATTR: OnceLock<Regex> = OnceLock::new();
    static INCLUDE: OnceLock<Regex> = OnceLock::new();
    static MANIFEST: OnceLock<Regex> = OnceLock::new();
    let dir = file.parent().unwrap_or(Path::new("."));
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = Vec::new();
    let attr = re(&ATTR, r#"#\[path\s*=\s*"([^"]+)"\s*\]"#).captures(line);
    let mod_caps = re(&MOD, r"^\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_]\w*)\s*;").captures(line);
    if let Some(caps) = &mod_caps {
        let m = caps.get(1).unwrap();
        let path_spec = attr.as_ref().map(|a| a.get(1).unwrap().as_str().to_string()).or_else(|| state.rust_path.take());
        state.rust_path = None;
        let cands = match path_spec {
            Some(spec) => vec![dir.join(spec)],
            None => {
                let base = if matches!(name.as_str(), "mod.rs" | "lib.rs" | "main.rs") { dir.to_path_buf() } else { dir.join(name.trim_end_matches(".rs")) };
                vec![base.join(format!("{}.rs", m.as_str())), base.join(m.as_str()).join("mod.rs")]
            }
        };
        let (start, end) = match &attr {
            Some(a) => (a.get(1).unwrap().start(), a.get(1).unwrap().end()),
            None => (m.start(), m.end()),
        };
        out.push(Found { start, end, cands, dir_ok: false });
    } else if let Some(a) = &attr {
        state.rust_path = Some(a.get(1).unwrap().as_str().to_string());
    } else if !line.trim().is_empty() && !line.trim_start().starts_with("//") {
        state.rust_path = None;
    }
    for caps in re(&INCLUDE, r#"\binclude(?:_str|_bytes)?!\s*\(\s*"([^"]+)""#).captures_iter(line) {
        let m = caps.get(1).unwrap();
        out.push(Found { start: m.start(), end: m.end(), cands: vec![dir.join(m.as_str())], dir_ok: false });
    }
    // include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/x")): from the folder of the crate's Cargo.toml.
    for caps in re(&MANIFEST, r#"concat!\s*\(\s*env!\s*\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*,\s*"([^"]+)""#).captures_iter(line) {
        let m = caps.get(1).unwrap();
        if let Some(base) = manifest_dir(file) {
            out.push(Found { start: m.start(), end: m.end(), cands: vec![base.join(m.as_str().trim_start_matches('/'))], dir_ok: false });
        }
    }
    out
}

fn scan_c(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r#"^\s*#\s*(?:include|include_next|import)\s*(?:"([^"]+)"|<([^>]+)>)"#);
    let Some(caps) = r.captures(line) else { return Vec::new() };
    let dir = file.parent().unwrap_or(Path::new("."));
    let mut cands = Vec::new();
    let m = if let Some(q) = caps.get(1) {
        cands.push(dir.join(q.as_str()));
        q
    } else {
        caps.get(2).unwrap()
    };
    cands.extend(ctx.c_dirs.iter().map(|d| d.join(m.as_str())));
    if caps.get(1).is_some() {
        cands.push(ctx.root.join(m.as_str()));
    }
    vec![Found { start: m.start(), end: m.end(), cands, dir_ok: false }]
}

/// The word at the end of `\`-ed or `.`-ed text, no more.
fn php_dir_from(prefix: &str, count: Option<&str>, file: &Path) -> PathBuf {
    let mut dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    if prefix.starts_with("dirname(") && prefix.contains("__DIR__") {
        for _ in 0..count.and_then(|c| c.parse().ok()).unwrap_or(1) {
            dir = dir.parent().map(Path::to_path_buf).unwrap_or(dir);
        }
    }
    dir
}

fn scan_php(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static INCLUDE: OnceLock<Regex> = OnceLock::new();
    static USE: OnceLock<Regex> = OnceLock::new();
    static VIEW: OnceLock<Regex> = OnceLock::new();
    let dir = file.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    let r = re(&INCLUDE, r#"\b(?:include|require)(?:_once)?\b\s*\(?\s*(?:(__DIR__|dirname\(\s*__FILE__\s*\)|dirname\(\s*__DIR__\s*(?:,\s*(\d+))?\s*\))\s*\.\s*)?(['"])([^'"]+)['"]"#);
    for caps in r.captures_iter(line) {
        let m = caps.get(4).unwrap();
        let spec = m.as_str();
        let cands = match caps.get(1) {
            Some(prefix) => vec![php_dir_from(prefix.as_str(), caps.get(2).map(|c| c.as_str()), file).join(spec.trim_start_matches(['/', '\\']))],
            None if Path::new(spec).is_absolute() => vec![PathBuf::from(spec)],
            // Without __DIR__, PHP looks where it was run from (taken to be the project's folder), then beside the file.
            None => vec![ctx.root.join(spec), dir.join(spec)],
        };
        out.push(Found { start: m.start(), end: m.end(), cands, dir_ok: false });
    }
    // use App\Models\User; and use App\{A, B\C};
    if let Some(caps) = re(&USE, r"^\s*use\s+([^;]+);").captures(line) {
        let body = caps.get(1).unwrap();
        let text = body.as_str();
        if !text.starts_with("function ") && !text.starts_with("const ") {
            // Each class written, where its text is in the line, and its whole name.
            let mut names: Vec<(usize, usize, String)> = Vec::new();
            if let (Some(open), Some(close)) = (text.find('{'), text.rfind('}')) {
                let prefix = text[..open].trim().trim_start_matches('\\').to_string();
                let mut at = open + 1;
                for part in text[open + 1..close].split(',') {
                    let name = part.split_whitespace().next().unwrap_or("");
                    if !name.is_empty() {
                        let start = body.start() + at + part.find(name).unwrap_or(0);
                        names.push((start, start + name.len(), format!("{prefix}{name}")));
                    }
                    at += part.len() + 1;
                }
            } else {
                let mut at = 0;
                for part in text.split(',') {
                    let name = part.split_whitespace().next().unwrap_or("");
                    if !name.is_empty() {
                        let start = body.start() + at + part.find(name).unwrap_or(0);
                        names.push((start, start + name.len(), name.trim_start_matches('\\').to_string()));
                    }
                    at += part.len() + 1;
                }
            }
            if let Some(c) = ctx.composer(dir) {
                for (start, end, class) in names {
                    let cands: Vec<PathBuf> = c
                        .psr4
                        .iter()
                        .filter_map(|(prefix, folders)| {
                            let rest = class.strip_prefix(prefix.trim_matches('\\'))?.trim_start_matches('\\');
                            (!rest.is_empty()).then(|| folders.iter().map(|f| f.join(format!("{}.php", rest.replace('\\', "/")))).collect::<Vec<_>>())
                        })
                        .next()
                        .unwrap_or_default();
                    if !cands.is_empty() {
                        out.push(Found { start, end, cands, dir_ok: false });
                    }
                }
            }
        }
    }
    // view('emails.welcome') in a controller: a Blade template.
    for caps in re(&VIEW, r#"\b(?:view|View::make)\(\s*['"]([^'"]+)['"]"#).captures_iter(line) {
        let m = caps.get(1).unwrap();
        out.push(Found { start: m.start(), end: m.end(), cands: blade_cands(ctx, file, m.as_str()), dir_ok: false });
    }
    out
}

fn template_dirs(ctx: &Ctx, file: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = file.ancestors().skip(1).take_while(|d| d.starts_with(&ctx.root)).filter(|d| d.file_name().is_some_and(|n| n == "templates" || n == "views")).map(Path::to_path_buf).take(1).collect();
    for sub in ["templates", "resources/views", "views", "app/Resources/views"] {
        v.push(ctx.root.join(sub));
    }
    v.push(file.parent().unwrap_or(Path::new(".")).to_path_buf());
    v
}

fn blade_cands(ctx: &Ctx, file: &Path, name: &str) -> Vec<PathBuf> {
    let path = name.replace('.', "/");
    template_dirs(ctx, file).iter().flat_map(|d| [d.join(format!("{path}.blade.php")), d.join(format!("{path}.php"))]).collect()
}

fn scan_twig(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static TAG: OnceLock<Regex> = OnceLock::new();
    static FUNC: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    for r in [re(&TAG, r#"\{%-?\s*(?:include|extends|embed|import|from|use|sandbox)\s+\(?\s*['"]([^'"]+)['"]"#), re(&FUNC, r#"\b(?:include|source|template_from_string)\(\s*['"]([^'"]+)['"]"#)] {
        for caps in r.captures_iter(line) {
            let m = caps.get(1).unwrap();
            let cands = template_dirs(ctx, file).iter().map(|d| d.join(m.as_str())).collect();
            out.push(Found { start: m.start(), end: m.end(), cands, dir_ok: false });
        }
    }
    out
}

fn scan_blade(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static A: OnceLock<Regex> = OnceLock::new();
    static B: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    for r in [re(&A, r#"@(?:include|includeIf|extends|each|component|livewire)\s*\(\s*['"]([^'"]+)['"]"#), re(&B, r#"@(?:includeWhen|includeUnless)\s*\([^,]+,\s*['"]([^'"]+)['"]"#)] {
        for caps in r.captures_iter(line) {
            let m = caps.get(1).unwrap();
            out.push(Found { start: m.start(), end: m.end(), cands: blade_cands(ctx, file, m.as_str()), dir_ok: false });
        }
    }
    out
}

/// Where a path written in a web page, stylesheet or Markdown file may be: beside the file, or (written with a
/// leading slash) from the project's folder and the usual folders a site is served from.
fn web_cands(ctx: &Ctx, file: &Path, spec: &str) -> Vec<PathBuf> {
    match spec.strip_prefix('/') {
        Some(rest) => ["", "public", "static", "www", "web", "dist", "assets"].iter().map(|d| ctx.root.join(d).join(rest)).collect(),
        None => vec![file.parent().unwrap_or(Path::new(".")).join(spec)],
    }
}

fn scan_css(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static IMPORT: OnceLock<Regex> = OnceLock::new();
    static QUOTED: OnceLock<Regex> = OnceLock::new();
    static URL: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    for caps in re(&IMPORT, r"@(?:import|use|forward)\s+([^;]+)").captures_iter(line) {
        let list = caps.get(1).unwrap();
        for q in re(&QUOTED, r#"['"]([^'"]+)['"]"#).captures_iter(list.as_str()) {
            let m = q.get(1).unwrap();
            let spec = clean_spec(m.as_str());
            if is_remote(&spec) || spec.starts_with('~') {
                continue;
            }
            let mut cands = Vec::new();
            for exact in web_cands(ctx, file, &spec) {
                cands.push(exact.clone());
                // Sass and Less leave the ending off, and may name a partial (_name.scss) or a folder's index.
                if exact.extension().is_none() {
                    let name = exact.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let parent = exact.parent().unwrap_or(Path::new(".")).to_path_buf();
                    for e in ["scss", "sass", "css", "less"] {
                        cands.push(parent.join(format!("_{name}.{e}")));
                        cands.push(parent.join(format!("{name}.{e}")));
                    }
                    cands.push(exact.join("_index.scss"));
                    cands.push(exact.join("index.scss"));
                }
            }
            out.push(Found { start: list.start() + m.start(), end: list.start() + m.end(), cands, dir_ok: false });
        }
    }
    for caps in re(&URL, r#"url\(\s*(['"]?)([^'")\s]+)(['"]?)\s*\)"#).captures_iter(line) {
        let m = caps.get(2).unwrap();
        let spec = clean_spec(m.as_str());
        if is_remote(&spec) || spec.starts_with("data:") {
            continue;
        }
        out.push(Found { start: m.start(), end: m.end(), cands: web_cands(ctx, file, &spec), dir_ok: false });
    }
    out
}

fn scan_html(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r#"(?i)\b(src|href|poster|data|action|srcset|data-src)\s*=\s*(?:"([^"]*)"|'([^']*)')"#);
    let mut out = Vec::new();
    for caps in r.captures_iter(line) {
        let attr = caps.get(1).unwrap().as_str().to_lowercase();
        let value = caps.get(2).or_else(|| caps.get(3)).unwrap();
        let mut pieces: Vec<(usize, &str)> = Vec::new();
        if attr == "srcset" {
            let mut at = 0;
            for part in value.as_str().split(',') {
                let word = part.split_whitespace().next().unwrap_or("");
                if !word.is_empty() {
                    pieces.push((at + part.find(word).unwrap_or(0), word));
                }
                at += part.len() + 1;
            }
        } else {
            pieces.push((0, value.as_str()));
        }
        for (off, word) in pieces {
            let spec = clean_spec(word);
            if is_remote(&spec) {
                continue;
            }
            let mut cands = web_cands(ctx, file, &spec);
            // A link to a folder is served its index page.
            cands.extend(web_cands(ctx, file, &spec).into_iter().map(|c| c.join("index.html")));
            out.push(Found { start: value.start() + off, end: value.start() + off + word.len(), cands, dir_ok: false });
        }
    }
    out
}

fn scan_markdown(ctx: &Ctx, file: &Path, line: &str) -> Vec<Found> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    static DEF: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    let mut found = |m: regex::Match<'_>| {
        let written = m.as_str().trim_start_matches('<').trim_end_matches('>');
        let skipped = m.as_str().len() - m.as_str().trim_start_matches('<').len();
        let spec = clean_spec(written);
        if is_remote(&spec) {
            return;
        }
        let mut cands = web_cands(ctx, file, &spec);
        let more: Vec<PathBuf> = cands.iter().filter(|c| c.extension().is_none()).map(|c| PathBuf::from(format!("{}.md", c.display()))).collect();
        cands.extend(more);
        out.push(Found { start: m.start() + skipped, end: m.start() + skipped + written.len(), cands, dir_ok: true });
    };
    for caps in re(&LINK, r#"!?\[[^\]]*\]\(\s*(<[^>]+>|[^)\s]+)"#).captures_iter(line) {
        found(caps.get(1).unwrap());
    }
    if let Some(caps) = re(&DEF, r"^\s{0,3}\[[^\]]+\]:\s*(<[^>]+>|\S+)").captures(line) {
        found(caps.get(1).unwrap());
    }
    out
}

/// A line of assembly with its comment cut off (after a `;`, or the whole line for one that starts with `*`).
fn without_comment(line: &str) -> &str {
    if line.trim_start().starts_with('*') {
        return "";
    }
    let mut quote: Option<char> = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, ';') => return &line[..i],
            _ => {}
        }
    }
    line
}

fn scan_asm(ctx: &Ctx, file: &Path, line: &str, incdirs: &[PathBuf]) -> Vec<Found> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r#"(?i)(?:^|[\s:])[.!]?(include|incsrc|incbin|incdir|inchob|inctrd|binary|bin|source|src|use|get|insert|incbin_)\b[ \t]*("[^"]*"|'[^']*'|[^\s;,]+)"#);
    let code = without_comment(line);
    let mut out = Vec::new();
    let dir = file.parent().unwrap_or(Path::new("."));
    for caps in r.captures_iter(code) {
        let word = caps.get(1).unwrap().as_str().to_lowercase();
        let operand = caps.get(2).unwrap();
        let quoted = operand.as_str().starts_with(['"', '\'']);
        if !quoted && !matches!(word.as_str(), "include" | "incbin" | "incdir") {
            continue;
        }
        let (start, end) = if quoted { (operand.start() + 1, operand.end() - 1) } else { (operand.start(), operand.end()) };
        if end <= start {
            continue;
        }
        let spec = code[start..end].replace('\\', "/");
        let is_dir = word == "incdir";
        let mut cands: Vec<PathBuf> = Vec::new();
        let assign = spec.find(':').filter(|i| *i > 1);
        if let Some(i) = assign {
            // An Amiga assign such as include:, which no folder of this computer is; the rest is looked for in the
            // include folders, and in the project.
            let rest = &spec[i + 1..];
            cands.extend(ctx.asm_dirs.iter().chain(incdirs).map(|d| d.join(rest)));
            cands.push(ctx.root.join(rest));
            cands.push(dir.join(rest));
        } else if Path::new(&spec).is_absolute() {
            cands.push(PathBuf::from(&spec));
        } else {
            cands.push(dir.join(&spec));
            cands.push(ctx.root.join(&spec));
            if !is_dir {
                cands.extend(incdirs.iter().chain(&ctx.asm_dirs).map(|d| d.join(&spec)));
            }
        }
        out.push(Found { start, end, cands, dir_ok: is_dir });
    }
    out
}

fn refs(kind: Kind, ctx: &Ctx, file: &Path, line: &str, state: &mut FileState, incdirs: &[PathBuf]) -> Vec<Found> {
    match kind {
        Kind::Js => scan_js(ctx, file, line),
        Kind::Python => scan_python(ctx, file, line),
        Kind::Rust => scan_rust(ctx, file, line, state),
        Kind::C => scan_c(ctx, file, line),
        Kind::Php => scan_php(ctx, file, line),
        Kind::Twig => scan_twig(ctx, file, line),
        Kind::Blade => scan_blade(ctx, file, line),
        Kind::Css => scan_css(ctx, file, line),
        Kind::Html => scan_html(ctx, file, line),
        Kind::Markdown => scan_markdown(ctx, file, line),
        Kind::Asm => scan_asm(ctx, file, line, incdirs),
    }
}

/// Reads a text file if it is one and not too big.
fn read_text(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MOST_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    if bytes[..bytes.len().min(4096)].contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn push(list: &Mutex<Vec<Usage>>, limit: usize, job: &UsagesJob, usage: Usage) {
    let mut list = list.lock().unwrap();
    if list.len() >= limit {
        job.truncated.store(true, Ordering::Relaxed);
    } else {
        list.push(usage);
    }
}

/// Whether a reference lands on anything at all: the first place its tool looks that holds something.
fn lands_anywhere(cands: &[PathBuf], dir_ok: bool) -> bool {
    cands.iter().map(|c| norm(c)).any(|c| c.is_file() || (dir_ok && c.is_dir()))
}

/// Whether the word at `at` is an HTML or XML tag's name (`<img`, `</img`), not a reference to anything.
fn is_tag_name(line: &str, at: usize) -> bool {
    let before = &line.as_bytes()[..at];
    before.ends_with(b"<") || before.ends_with(b"</")
}

fn scan_file(ctx: &Ctx, path: &Path, incdirs: &[PathBuf], job: &UsagesJob) {
    if (!ctx.folder && same(&norm(path), &ctx.target)) || (ctx.folder && under(&norm(path), &ctx.target)) {
        return;
    }
    let kinds = kinds_of(path);
    let Some(text) = read_text(path) else { return };
    let low = text.to_ascii_lowercase();
    // A file that doesn't hold the name can't use the file: the quickest way out for most of them.
    if !ctx.folder && !ctx.needles.iter().any(|n| low.contains(n.as_str())) {
        return;
    }
    let named = ctx.names.as_ref().is_some_and(|r| r.is_match(&low));
    let mut state = FileState::default();
    let mut seen: Vec<(usize, usize)> = Vec::new();
    for (n, (line, lower)) in text.lines().zip(low.lines()).enumerate() {
        if line.len() > MOST_LINE {
            continue;
        }
        let mut landed = false;
        // References on the line that land somewhere, here or on another file: the name inside one isn't a
        // possible match (`#include "gfx.h"` beside its own gfx.h means that one).
        let mut taken: Vec<(usize, usize)> = Vec::new();
        for kind in &kinds {
            for found in refs(*kind, ctx, path, line, &mut state, incdirs) {
                if let Some(to) = ctx.lands(&found.cands, found.dir_ok)
                    && !seen.contains(&(n, found.start))
                {
                    seen.push((n, found.start));
                    landed = true;
                    taken.push((found.start, found.end));
                    let hit = Hit { path: path.to_path_buf(), line: n, start: found.start, end: found.end, text: line.to_string(), ends_at: None };
                    push(&job.resolved, MOST_USAGES, job, Usage { hit, to: Some(to) });
                } else if lands_anywhere(&found.cands, found.dir_ok) {
                    taken.push((found.start, found.end));
                }
            }
        }
        let loose = |m: &regex::Match| !taken.iter().any(|(s, e)| m.start() >= *s && m.end() <= *e) && !is_tag_name(lower, m.start());
        if named && !landed && let Some(found) = ctx.names.as_ref().and_then(|r| r.find_iter(lower).find(|m| loose(m))) {
            let hit = Hit { path: path.to_path_buf(), line: n, start: found.start(), end: found.end(), text: line.to_string(), ends_at: None };
            push(&job.possible, MOST_POSSIBLE, job, Usage { hit, to: None });
        }
    }
}

/// The folders a project's C sources are built with `-I`, from compile_commands.json, Visual Studio Code's
/// c_cpp_properties.json, a Makefile and CMake, and the usual ones.
fn c_include_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut add = |d: PathBuf| {
        let d = norm(&d);
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    };
    if let Some(Value::Array(list)) = std::fs::read_to_string(root.join("compile_commands.json")).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        for entry in list.iter().take(5000) {
            let base = entry.get("directory").and_then(Value::as_str).map(PathBuf::from).unwrap_or_else(|| root.to_path_buf());
            let words: Vec<String> = match (entry.get("arguments").and_then(Value::as_array), entry.get("command").and_then(Value::as_str)) {
                (Some(a), _) => a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect(),
                (None, Some(c)) => c.split_whitespace().map(str::to_string).collect(),
                _ => Vec::new(),
            };
            let mut it = words.iter();
            while let Some(w) = it.next() {
                let value = if w == "-I" || w == "-isystem" || w == "-iquote" || w == "/I" { it.next().cloned() } else { w.strip_prefix("-I").or_else(|| w.strip_prefix("/I")).map(str::to_string) };
                if let Some(v) = value {
                    add(base.join(v));
                }
            }
        }
    }
    if let Some(value) = std::fs::read_to_string(root.join(".vscode/c_cpp_properties.json")).ok().and_then(|t| lenient_json(&t)) {
        for config in value.get("configurations").and_then(Value::as_array).into_iter().flatten() {
            for p in config.get("includePath").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                let p = p.replace("${workspaceFolder}", &root.to_string_lossy()).replace("${workspaceRoot}", &root.to_string_lossy());
                add(root.join(p.trim_end_matches("/**").trim_end_matches('*')));
            }
        }
    }
    if let Ok(make) = std::fs::read_to_string(root.join("Makefile")) {
        static R: OnceLock<Regex> = OnceLock::new();
        for caps in re(&R, r"(?:^|\s)-I\s*([^\s$()]+)").captures_iter(&make) {
            add(root.join(&caps[1]));
        }
    }
    if let Ok(cmake) = std::fs::read_to_string(root.join("CMakeLists.txt")) {
        static R: OnceLock<Regex> = OnceLock::new();
        for caps in re(&R, r"(?i)(target_)?include_directories\s*\(([^)]*)\)").captures_iter(&cmake) {
            let mut words = caps[2].split_whitespace();
            if caps.get(1).is_some() {
                words.next();
            }
            for w in words {
                if matches!(w.to_uppercase().as_str(), "PUBLIC" | "PRIVATE" | "INTERFACE" | "SYSTEM" | "BEFORE" | "AFTER") {
                    continue;
                }
                let w = w.trim_matches('"').replace("${CMAKE_SOURCE_DIR}", &root.to_string_lossy()).replace("${PROJECT_SOURCE_DIR}", &root.to_string_lossy()).replace("${CMAKE_CURRENT_SOURCE_DIR}", &root.to_string_lossy());
                add(root.join(w));
            }
        }
    }
    for usual in ["include", "inc", "src"] {
        add(root.join(usual));
    }
    dirs
}

/// The folders INCDIR names anywhere in the project's assembly: an assembler keeps them for everything it reads
/// after, so they are searched for every file.
fn gathered_incdirs(ctx: &Ctx, files: &[PathBuf], job: &UsagesJob) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for file in files {
        if job.cancel.load(Ordering::Relaxed) {
            break;
        }
        if !kinds_of(file).contains(&Kind::Asm) {
            continue;
        }
        let Some(text) = read_text(file) else { continue };
        if !text.to_ascii_lowercase().contains("incdir") {
            continue;
        }
        let dir = file.parent().unwrap_or(Path::new("."));
        for line in text.lines() {
            for found in scan_asm(ctx, file, line, &[]) {
                if found.dir_ok {
                    let spec = line[found.start..found.end].replace('\\', "/");
                    for place in [dir.join(&spec), ctx.root.join(&spec)] {
                        let place = norm(&place);
                        if place.is_dir() && !dirs.contains(&place) {
                            dirs.push(place);
                        }
                    }
                }
            }
        }
    }
    dirs
}

/// Starts looking, on background threads; the job fills in as files are read.
pub fn start(ask: Ask) -> Arc<UsagesJob> {
    let job = Arc::new(UsagesJob::default());
    let worker = job.clone();
    std::thread::spawn(move || {
        // If this fails, the search ends rather than appearing to run for ever.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(ask, &worker)));
        worker.finished.store(true, Ordering::SeqCst);
    });
    job
}

/// What to look for as a possible match: a file's name; for a folder, its own name as a whole word and the names
/// of the files inside it (not so many that it's slow).
fn names_pattern(target: &Path, folder: bool, files: &[PathBuf], name: &str) -> Option<Regex> {
    let mut alts: Vec<String> = Vec::new();
    if folder {
        if !name.is_empty() {
            alts.push(format!(r"\b{}\b", regex::escape(name)));
        }
        let inside = norm(target);
        let mut inner: Vec<String> = files.iter().filter(|f| under(&norm(f), &inside)).filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())).filter(|n| n.contains('.') && n.len() >= 4).collect();
        inner.sort();
        inner.dedup();
        alts.extend(inner.iter().take(500).map(|n| regex::escape(n)));
    } else if !name.is_empty() {
        alts.push(regex::escape(name));
    }
    if alts.is_empty() { None } else { Regex::new(&alts.join("|")).ok() }
}

fn context(ask: &Ask, files: &[PathBuf]) -> Ctx {
    let target = norm(&ask.target);
    let name = target.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let base = name.split('.').next().unwrap_or("").to_string();
    let mut needles = vec![base.clone()];
    // A Sass partial (_vars.scss) is imported without its underscore (`@import 'vars'`).
    if let Some(bare) = base.strip_prefix('_') {
        needles.push(bare.to_string());
    }
    if matches!(base.as_str(), "index" | "__init__" | "mod")
        && let Some(parent) = target.parent().and_then(Path::file_name)
    {
        needles.push(parent.to_string_lossy().to_ascii_lowercase());
    }
    needles.retain(|n| !n.is_empty());
    let root = norm(&ask.root);
    let mut asm_dirs: Vec<PathBuf> = ask.include_dirs.iter().map(|d| norm(d)).collect();
    for usual in ["include", "includes", "inc"] {
        asm_dirs.push(root.join(usual));
    }
    let names = names_pattern(&ask.target, ask.folder, files, &name);
    Ctx { target, folder: ask.folder, names, needles, c_dirs: c_include_dirs(&root), asm_dirs, root, ts: Mutex::default(), composer: Mutex::default() }
}

fn run(ask: Ask, job: &UsagesJob) {
    let files: Vec<PathBuf> = if ask.walk {
        crate::workspace::index_with(&ask.root, &[], &crate::workspace::Options::default()).0
    } else {
        ask.files.clone()
    };
    let mut ctx = context(&ask, &files);
    ctx.c_dirs.extend(ask.include_dirs.iter().map(|d| norm(d)));
    let files: Vec<PathBuf> = files.into_iter().filter(|f| is_read(f)).collect();
    job.total.store(files.len(), Ordering::Relaxed);
    let incdirs = gathered_incdirs(&ctx, &files, job);
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= files.len() || job.cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scan_file(&ctx, &files[i], &incdirs, job)));
                    job.done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
}

/// The folder a loose file's usages are looked for in: the project it's part of (the nearest folder with a Git or
/// package file above it), or else the folder it's in.
pub fn scope_root(path: &Path) -> PathBuf {
    let start = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    for dir in start.ancestors().take(8) {
        if [".git", "package.json", "Cargo.toml", "composer.json", "pyproject.toml", "Makefile", "CMakeLists.txt"].iter().any(|m| dir.join(m).exists()) {
            return dir.to_path_buf();
        }
    }
    start.to_path_buf()
}

/// The usages grouped by the file they're in, the files in order and the lines in each.
pub fn grouped(list: &[Usage]) -> Vec<(PathBuf, Vec<Usage>)> {
    let mut files: Vec<(PathBuf, Vec<Usage>)> = Vec::new();
    let mut places: HashMap<PathBuf, usize> = HashMap::new();
    for usage in list {
        let at = *places.entry(usage.hit.path.clone()).or_insert_with(|| {
            files.push((usage.hit.path.clone(), Vec::new()));
            files.len() - 1
        });
        files[at].1.push(usage.clone());
    }
    files.sort_by_cached_key(|f| f.0.to_string_lossy().to_lowercase());
    for (_, hits) in &mut files {
        hits.sort_by_key(|u| (u.hit.line, u.hit.start));
    }
    files
}

#[cfg(test)]
#[path = "usages_tests.rs"]
mod tests;

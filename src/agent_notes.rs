//! Investigation notes: what an agent (or the person) has found out, guessed or doesn't know about a program being
//! taken apart, each tied to a place in it, kept in the project for the next session, the next agent and the team.
//!
//! A note is a **finding** (something checked and true), a **guess** (something likely, not yet checked) or an
//! **unknown** (a question still open), at an address in the program or a line of its disassembly, with a few
//! words of text. It's open until it's settled, and settling it takes a few words saying how it came out.
//!
//! The notes of one program are one readable file in `.limoniter/notes/`, which is committed with the code as the
//! team's memory is, so the team sees them and they work without a team too. The agents get tools to record, list,
//! change and settle notes; the person sees the same notes in the disassembly tab (a mark on the line, the note on
//! hover) and in a list beside the editor, where a click goes to the line.

use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The folder of notes in a project, under the project's own `.limoniter`.
pub const FOLDER: &str = ".limoniter/notes";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Finding,
    Guess,
    Unknown,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Finding, Kind::Guess, Kind::Unknown];

    /// The word the file and the tools use.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Finding => "finding",
            Kind::Guess => "guess",
            Kind::Unknown => "unknown",
        }
    }

    pub fn from_word(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.word().eq_ignore_ascii_case(word.trim()))
    }

    /// The word the person reads.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Finding => crate::i18n::tr("Finding"),
            Kind::Guess => crate::i18n::tr("Guess"),
            Kind::Unknown => crate::i18n::tr("Unknown"),
        }
    }

    pub fn colour(self) -> eframe::egui::Color32 {
        match self {
            Kind::Finding => eframe::egui::Color32::from_rgb(92, 184, 112),
            Kind::Guess => eframe::egui::Color32::from_rgb(226, 170, 60),
            Kind::Unknown => eframe::egui::Color32::from_rgb(120, 150, 230),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u32,
    pub kind: Kind,
    /// The place in the program: an address (and the end of a range of them), or a line of the disassembly
    /// (counted from 1), or neither for a note about the program as a whole.
    pub from: Option<u64>,
    pub to: Option<u64>,
    pub line: Option<usize>,
    /// Settled, and how it came out.
    pub settled: Option<String>,
    pub text: String,
    pub by: String,
    pub date: String,
}

impl Note {
    /// The place in words (`$C000`, `$C000-$C0FF`, `line 12`), or empty.
    pub fn place(&self) -> String {
        match (self.from, self.to, self.line) {
            (Some(a), Some(b), _) => format!("${a:X}-${b:X}"),
            (Some(a), None, _) => format!("${a:X}"),
            (None, _, Some(line)) => format!("line {line}"),
            _ => String::new(),
        }
    }

    /// Whether any of this note's addresses are in the range.
    pub fn in_range(&self, low: u64, high: u64) -> bool {
        let Some(from) = self.from else { return false };
        let to = self.to.unwrap_or(from);
        from <= high && to >= low
    }
}

/// The notes on one program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteFile {
    /// The program as the notes name it: its path from the project, with `/`.
    pub program: String,
    pub notes: Vec<Note>,
}

// ---------- Reading and writing ----------

/// An address as typed: `$C000`, `0xC000`, `C000h` or decimal.
pub fn parse_number(text: &str) -> Option<u64> {
    let text = text.trim().trim_end_matches(',');
    if let Some(hex) = text.strip_prefix('$').or_else(|| text.strip_prefix("0x")).or_else(|| text.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).ok();
    }
    if let Some(hex) = text.strip_suffix('h').or_else(|| text.strip_suffix('H')) {
        return u64::from_str_radix(hex, 16).ok();
    }
    text.parse().ok()
}

/// An address or a range of them (`$C000`, `$C000-$C0FF`, `$C000..$C0FF`).
pub fn parse_range(text: &str) -> Option<(u64, Option<u64>)> {
    let text = text.trim();
    for separator in ["..", "-", "\u{2013}"] {
        if let Some((a, b)) = text.split_once(separator).filter(|(a, _)| !a.trim().is_empty()) {
            let (a, b) = (parse_number(a)?, parse_number(b)?);
            return Some(if a <= b { (a, Some(b)) } else { (b, Some(a)) });
        }
    }
    parse_number(text).map(|a| (a, None))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The file's text for the notes of one program.
pub fn render(file: &NoteFile) -> String {
    let mut text = format!("# Investigation notes: {}\n\nWhat has been found out, guessed and left open about this program, kept by Limoniter and the agents that work with it. Each note is tied to an address or a line of its disassembly.\n", file.program);
    for note in &file.notes {
        let place = note.place();
        text.push_str(&format!("\n## {}. {}{}\n", note.id, note.kind.word(), if place.is_empty() { String::new() } else { format!(" at {place}") }));
        match &note.settled {
            Some(outcome) => text.push_str(&format!("Status: settled{}\n", if outcome.is_empty() { String::new() } else { format!(": {}", one_line(outcome)) })),
            None => text.push_str("Status: open\n"),
        }
        if !note.by.is_empty() || !note.date.is_empty() {
            text.push_str(&format!("By: {}{}{}\n", note.by, if note.by.is_empty() || note.date.is_empty() { "" } else { ", " }, note.date));
        }
        text.push('\n');
        text.push_str(note.text.trim());
        text.push('\n');
    }
    text
}

/// The notes in a file's text. What isn't a note is left out; a file the person edited by hand keeps what can be read.
pub fn parse(text: &str) -> NoteFile {
    let mut file = NoteFile::default();
    let mut current: Option<(Note, bool, Vec<String>)> = None;
    let finish = |current: &mut Option<(Note, bool, Vec<String>)>, file: &mut NoteFile| {
        if let Some((mut note, _, body)) = current.take() {
            note.text = body.join("\n").trim().to_string();
            file.notes.push(note);
        }
    };
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            finish(&mut current, &mut file);
            current = parse_head(head).map(|note| (note, true, Vec::new()));
            continue;
        }
        if let Some(name) = line.strip_prefix("# Investigation notes:") {
            file.program = name.trim().to_string();
            continue;
        }
        let Some((note, in_fields, body)) = current.as_mut() else { continue };
        if *in_fields {
            if let Some(status) = line.strip_prefix("Status:") {
                let status = status.trim();
                note.settled = status.strip_prefix("settled").map(|rest| rest.trim_start_matches(':').trim().to_string());
                continue;
            }
            if let Some(by) = line.strip_prefix("By:") {
                let by = by.trim();
                match by.rsplit_once(", ") {
                    Some((who, date)) => (note.by, note.date) = (who.to_string(), date.to_string()),
                    None => note.by = by.to_string(),
                }
                continue;
            }
            if line.trim().is_empty() {
                *in_fields = false;
                continue;
            }
            *in_fields = false;
        }
        body.push(line.to_string());
    }
    finish(&mut current, &mut file);
    file
}

fn parse_head(head: &str) -> Option<Note> {
    let (id, rest) = head.split_once('.')?;
    let id: u32 = id.trim().parse().ok()?;
    let rest = rest.trim();
    let (word, place) = match rest.split_once(" at ") {
        Some((word, place)) => (word, place.trim()),
        None => (rest, ""),
    };
    let kind = Kind::from_word(word)?;
    let (mut from, mut to, mut line) = (None, None, None);
    if let Some(n) = place.strip_prefix("line ") {
        line = n.trim().parse().ok();
    } else if let Some((a, b)) = parse_range(place) {
        (from, to) = (Some(a), b);
    }
    Some(Note { id, kind, from, to, line, settled: None, text: String::new(), by: String::new(), date: String::new() })
}

/// The file's name for a program: its path with `/` made `--` and anything odd made `_`, and `.md`.
pub fn file_name(program: &str) -> String {
    let mut name = String::new();
    for c in program.trim().chars() {
        match c {
            '/' | '\\' => name.push_str("--"),
            c if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') => name.push(c),
            _ => name.push('_'),
        }
    }
    let name = name.trim_matches(|c| c == '-' || c == '.').to_string();
    format!("{}.md", if name.is_empty() { "program".to_string() } else { name.chars().take(100).collect() })
}

pub fn folder(root: &Path) -> PathBuf {
    root.join(FOLDER)
}

/// How a program is named in the notes: its path from the project with `/`, or as given when it isn't in it.
pub fn program_key(root: &Path, program: &str) -> String {
    let program = program.trim();
    let path = Path::new(program);
    // Whatever starts with the project's folder is named from there (a path like `/proj/x` isn't absolute on
    // Windows, having no drive, but is still the project's).
    if let Ok(inside) = path.strip_prefix(root) {
        return inside.to_string_lossy().replace('\\', "/");
    }
    program.replace('\\', "/").trim_start_matches("./").to_string()
}

/// A program's notes (none if it has none yet).
pub fn load(root: &Path, program: &str) -> NoteFile {
    let key = program_key(root, program);
    let mut file = std::fs::read_to_string(folder(root).join(file_name(&key))).map(|text| parse(&text)).unwrap_or_default();
    file.program = key;
    file
}

pub fn save(root: &Path, file: &NoteFile) -> Result<(), String> {
    let dir = folder(root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::i18n::tf!("Couldn't make {}: {}", dir.display(), e))?;
    let path = dir.join(file_name(&file.program));
    // Written whole beside it and moved into place, so a reader never sees half a file.
    let part = path.with_extension("md.part");
    std::fs::write(&part, render(file)).and_then(|()| std::fs::rename(&part, &path)).map_err(|e| crate::i18n::tf!("Couldn't write {}: {}", path.display(), e))
}

/// Every program that has notes in the project.
pub fn all(root: &Path) -> Vec<NoteFile> {
    let Ok(read) = std::fs::read_dir(folder(root)) else { return Vec::new() };
    let mut files: Vec<NoteFile> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .map(|text| parse(&text))
        .filter(|f| !f.program.is_empty())
        .collect();
    files.sort_by(|a, b| a.program.cmp(&b.program));
    files
}

// ---------- Where the notes of a session go ----------

#[derive(Default)]
struct Roots {
    /// A session's folder (its own copy, when it works in one), by the session's name.
    sessions: HashMap<String, PathBuf>,
    /// The project's.
    project: Option<PathBuf>,
}

static ROOTS: Mutex<Option<Roots>> = Mutex::new(None);
/// One thing at a time reads and writes the files, so two agents' notes don't cross.
static LOCK: Mutex<()> = Mutex::new(());

fn with_roots<R>(use_it: impl FnOnce(&mut Roots) -> R) -> R {
    use_it(ROOTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Roots::default))
}

/// A session's folder, so what it records goes in its own copy of the project.
pub fn set_session_folder(who: &str, folder: &Path) {
    with_roots(|r| r.sessions.insert(who.to_string(), folder.to_path_buf()));
}

/// The project the window is in, for a session that has no folder of its own known.
pub fn set_project(folder: Option<&Path>) {
    with_roots(|r| r.project = folder.map(Path::to_path_buf));
}

pub fn root_for(who: Option<&str>) -> Option<PathBuf> {
    with_roots(|r| who.and_then(|w| r.sessions.get(w).cloned()).or_else(|| r.project.clone()))
}

// ---------- The tools ----------

/// The tools, as `tools/list` gives them.
pub fn tools() -> Value {
    let object = |properties: Value, required: &[&str]| json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false });
    let tool = |name: &str, description: &str, schema: Value, read_only: bool| json!({ "name": name, "description": description, "inputSchema": schema, "annotations": { "readOnlyHint": read_only, "destructiveHint": false, "openWorldHint": false } });
    let file = json!({ "type": "string", "description": "The program the note is about, as a path from the project (games/elite.prg)" });
    let place = json!({ "type": "string", "description": "An address ($C000, 0xC000) or a range ($C000-$C0FF) in the program" });
    let kind = json!({ "type": "string", "enum": ["finding", "guess", "unknown"], "description": "finding: checked and true. guess: likely, not checked. unknown: a question still open" });
    json!([
        tool("record_note", "Record an investigation note about a program you are taking apart: a finding (checked), a guess (likely, not checked) or an unknown (a question), tied to an address in the program or a line of its disassembly. The note is kept in the project (.limoniter/notes/, committed with the code), where the person and the others in the team see it, and shown on that line in the disassembly. Say what you know and how, in a few words; settle a guess or an unknown with settle_note when you find out.", object(json!({ "file": file, "kind": kind, "address": place, "line": { "type": "integer", "description": "A line of the disassembly (from 1), if there's no address" }, "text": { "type": "string" } }), &["file", "kind", "text"]), false),
        tool("list_notes", "List investigation notes, so you don't repeat what is known: all of them, or only those on one program, of one kind, in a range of addresses, or open or settled.", object(json!({ "file": file, "kind": kind, "from": { "type": "string", "description": "The start of a range of addresses" }, "to": { "type": "string", "description": "The end of the range" }, "status": { "type": "string", "enum": ["open", "settled"] } }), &[]), true),
        tool("change_note", "Change a note: its text, its kind (a guess found true becomes a finding), or its place.", object(json!({ "file": file, "id": { "type": "integer" }, "text": { "type": "string" }, "kind": kind, "address": place, "line": { "type": "integer" } }), &["file", "id"]), false),
        tool("settle_note", "Settle a note: say how it came out (confirmed, wrong, no longer matters) in a few words. It stays in the file as settled.", object(json!({ "file": file, "id": { "type": "integer" }, "outcome": { "type": "string" } }), &["file", "id", "outcome"]), false),
    ])
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "record_note" | "list_notes" | "change_note" | "settle_note")
}

fn note_json(program: &str, note: &Note) -> Value {
    json!({
        "file": program,
        "id": note.id,
        "kind": note.kind.word(),
        "place": note.place(),
        "status": if note.settled.is_some() { "settled" } else { "open" },
        "outcome": note.settled.clone().unwrap_or_default(),
        "text": note.text,
        "by": note.by,
        "date": note.date,
    })
}

/// The place in a call's arguments: an address (or a range) or a line.
fn place_in(args: &Value, note: &mut Note) -> Result<(), String> {
    let address = match args.get("address") {
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    if let Some(text) = address {
        let (from, to) = parse_range(&text).ok_or_else(|| format!("{text} isn't an address: write it like $C000, 0xC000 or 49152, or a range like $C000-$C0FF."))?;
        (note.from, note.to, note.line) = (Some(from), to, None);
    } else if let Some(line) = args.get("line").and_then(Value::as_u64).filter(|l| *l > 0) {
        (note.from, note.to, note.line) = (None, None, Some(line as usize));
    }
    Ok(())
}

/// Answers a tool for the session `who`. The text is what the agent reads; the flag says it failed.
pub fn call(who: Option<&str>, tool: &str, args: &Value) -> (String, bool) {
    let Some(root) = root_for(who) else { return ("There's no project open in Limoniter to keep the notes in.".to_string(), true) };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match call_in(&root, who.unwrap_or("an agent"), tool, args) {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    }
}

/// [`call`] against a project folder.
pub fn call_in(root: &Path, who: &str, tool: &str, args: &Value) -> Result<String, String> {
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let id = || args.get("id").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).map(|n| n as u32).ok_or_else(|| "Give the note's id (from list_notes).".to_string());
    let kind = || match text("kind") {
        Some(word) => Kind::from_word(&word).map(Some).ok_or_else(|| "A note's kind is finding, guess or unknown.".to_string()),
        None => Ok(None),
    };
    match tool {
        "record_note" => {
            let program = text("file").ok_or("Give the program the note is about.")?;
            let kind = kind()?.ok_or("Give the note's kind: finding, guess or unknown.")?;
            let body = text("text").ok_or("Give the note's text.")?;
            let mut file = load(root, &program);
            let mut note = Note { id: file.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1, kind, from: None, to: None, line: None, settled: None, text: body, by: who.to_string(), date: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string() };
            place_in(args, &mut note)?;
            let said = format!("Recorded {} {} {}", note.kind.word(), note.id, if note.place().is_empty() { "for the program as a whole".to_string() } else { format!("at {}", note.place()) });
            file.notes.push(note);
            save(root, &file)?;
            Ok(format!("{said} in {FOLDER}/{}.", file_name(&file.program)))
        }
        "list_notes" => {
            let only = text("file").map(|p| program_key(root, &p));
            let only_kind = kind()?;
            let range = match (text("from").map(|t| parse_number(&t).ok_or("from isn't an address.")), text("to").map(|t| parse_number(&t).ok_or("to isn't an address."))) {
                (None, None) => None,
                (a, b) => Some((a.transpose()?.unwrap_or(0), b.transpose()?.unwrap_or(u64::MAX))),
            };
            let status = text("status");
            let mut found = Vec::new();
            for file in all(root) {
                if only.as_ref().is_some_and(|p| *p != file.program) {
                    continue;
                }
                for note in &file.notes {
                    let wanted = only_kind.is_none_or(|k| k == note.kind)
                        && range.is_none_or(|(low, high)| note.in_range(low, high))
                        && status.as_deref().is_none_or(|s| (s == "settled") == note.settled.is_some());
                    if wanted {
                        found.push(note_json(&file.program, note));
                    }
                }
            }
            Ok(serde_json::to_string_pretty(&json!({ "notes": found })).unwrap_or_default())
        }
        "change_note" | "settle_note" => {
            let program = text("file").ok_or("Give the program the note is about.")?;
            let id = id()?;
            let mut file = load(root, &program);
            let new_kind = kind()?;
            let note = file.notes.iter_mut().find(|n| n.id == id).ok_or_else(|| format!("There's no note {id} on {program}."))?;
            if tool == "settle_note" {
                note.settled = Some(text("outcome").ok_or("Say how it came out.")?);
            } else {
                if let Some(body) = text("text") {
                    note.text = body;
                }
                if let Some(kind) = new_kind {
                    note.kind = kind;
                }
                place_in(args, note)?;
                // Changing a note that was settled opens it again: it's being worked on.
                note.settled = None;
            }
            save(root, &file)?;
            Ok(format!("{} note {id}.", if tool == "settle_note" { "Settled" } else { "Changed" }))
        }
        other => Err(format!("Limoniter doesn't have a tool called {other}")),
    }
}

// ---------- On the disassembly ----------

/// A note as the disassembly's line shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineNote {
    pub id: u32,
    pub kind: Kind,
    pub settled: bool,
    /// The words for the hover: kind, place, text, and how it was settled.
    pub words: String,
}

/// What each line of a disassembly is at: the address of the instruction or data it holds, if it holds any. Worked
/// out by assembling the listing again, which gives each line its place, so it's right for the 8-bit processors the
/// assembler knows; other listings give none, and their notes are tied to lines.
pub fn listing_addresses(cpu: crate::assemblers::Cpu, text: &str) -> Vec<Option<u64>> {
    let lines = text.lines().count();
    let mut at = vec![None; lines];
    let assembly = crate::asm::assemble(cpu.isa(), Path::new("disassembly.asm"), text, &|_| Err("no".into()));
    for placed in &assembly.lines {
        if placed.file == 0 && placed.line < lines && !placed.bytes.is_empty() && placed.address >= 0 {
            at[placed.line] = Some(placed.address as u64);
        }
    }
    at
}

/// The line a note belongs on: the one it names, or the last line at or before its address.
pub fn line_for(note: &Note, addresses: &[Option<u64>]) -> Option<usize> {
    if let Some(line) = note.line {
        return (line >= 1).then(|| line - 1);
    }
    let want = note.from?;
    let mut best: Option<(u64, usize)> = None;
    for (line, address) in addresses.iter().enumerate() {
        if let Some(a) = address.filter(|a| *a <= want)
            && best.is_none_or(|(b, _)| a >= b)
        {
            best = Some((a, line));
        }
    }
    best.map(|(_, line)| line)
}

/// The notes by the line they go on.
pub fn marks(file: &NoteFile, addresses: &[Option<u64>]) -> BTreeMap<usize, Vec<LineNote>> {
    let mut out: BTreeMap<usize, Vec<LineNote>> = BTreeMap::new();
    for note in &file.notes {
        let Some(line) = line_for(note, addresses) else { continue };
        let place = note.place();
        let mut words = format!("{}{}: {}", note.kind.label(), if place.is_empty() { String::new() } else { format!(" ({place})") }, note.text);
        if let Some(outcome) = &note.settled {
            words.push_str(&crate::i18n::tf!("\n(settled: {})", outcome));
        }
        out.entry(line).or_default().push(LineNote { id: note.id, kind: note.kind, settled: note.settled.is_some(), words });
    }
    out
}

#[cfg(test)]
#[path = "agent_notes_tests.rs"]
mod tests;

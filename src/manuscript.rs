//! A manuscript: a folder of Markdown chapters whose order, goals and days are kept in `manuscript.json` at its
//! root, with a note for each character in `Characters/` and each place in `Places/`. Everything here is plain
//! text and files, with no window in it, so it can be tested; the panel, the corkboard and the app's side are in
//! `manuscript_panel.rs`, `manuscript_board.rs` and `manuscript_host.rs`.
//!
//! What a chapter file looks like (any other editor can open it):
//!
//! ```text
//! # Chapter title
//! <!-- synopsis: what happens in the first scene -->
//! <!-- status: first draft -->
//!
//! Text of the first scene.
//!
//! * * *
//! <!-- synopsis: the second scene -->
//!
//! Text of the second.
//! ```
//!
//! The chapter's title is its first `# ` heading. A scene ends at a scene break: a line of `* * *` or `***` (any
//! three or more asterisks, with or without spaces) or a lone `#`; or at a `## ` heading, which starts a scene of
//! its own and names it (a heading right after a break names that scene). The notes of a scene are HTML comments
//! of their own lines, `<!-- synopsis: ... -->`, `note`, `status` (to do, first draft, revised, done) and `label`
//! (a colour), which Markdown doesn't print; they're read wherever they are in the scene and written right after
//! its break or heading. Words are counted without headings, comments, front matter, code, link addresses or markup.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const ORDER_FILE: &str = "manuscript.json";
pub const CHAPTERS_FOLDER: &str = "Chapters";
pub const CHARACTERS_FOLDER: &str = "Characters";
pub const PLACES_FOLDER: &str = "Places";
const FORMAT: &str = "limoniter-manuscript";
/// How many days the history keeps.
pub const MOST_DAYS: usize = 30;

// ---------- Status and label ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    ToDo,
    FirstDraft,
    Revised,
    Done,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::ToDo, Status::FirstDraft, Status::Revised, Status::Done];

    /// As it's written in a chapter, and shown (in English; translate before showing).
    pub fn name(self) -> &'static str {
        match self {
            Status::ToDo => "to do",
            Status::FirstDraft => "first draft",
            Status::Revised => "revised",
            Status::Done => "done",
        }
    }

    pub fn parse(text: &str) -> Option<Status> {
        let lower = text.trim().to_lowercase().replace(['-', '_'], " ");
        match lower.as_str() {
            "to do" | "todo" => Some(Status::ToDo),
            "first draft" | "draft" => Some(Status::FirstDraft),
            "revised" | "revision" => Some(Status::Revised),
            "done" | "final" => Some(Status::Done),
            _ => None,
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Status::ToDo => [150, 150, 150],
            Status::FirstDraft => [214, 148, 48],
            Status::Revised => [80, 140, 220],
            Status::Done => [90, 180, 100],
        }
    }
}

/// The label colours a scene can have, by the names written in the chapter.
pub const LABELS: [(&str, [u8; 3]); 6] = [("red", [200, 70, 70]), ("orange", [220, 130, 50]), ("yellow", [210, 185, 60]), ("green", [90, 170, 90]), ("blue", [70, 120, 210]), ("purple", [150, 90, 190])];

pub fn label_rgb(name: &str) -> Option<[u8; 3]> {
    LABELS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, rgb)| *rgb)
}

// ---------- Reading a chapter ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    /// The first scene, which has no break before it.
    None,
    Break,
    Heading,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    /// The first line of the scene's text, its break or heading included.
    pub start: usize,
    /// One past its last line.
    pub end: usize,
    /// Where the scene's notes are written: just after its break or heading.
    pub insert_at: usize,
    pub header: Header,
    /// The `## ` heading's words, or else the first of the text.
    pub title: String,
    pub synopsis: String,
    pub note: String,
    pub status: Status,
    pub label: String,
    pub words: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chapter {
    pub title: String,
    pub title_line: Option<usize>,
    pub scenes: Vec<Scene>,
    pub words: usize,
}

#[derive(Clone, Debug)]
struct Comment {
    start: usize,
    end: usize,
    /// On lines of its own.
    standalone: bool,
    key: String,
    value: String,
}

struct Prepared {
    /// Each line with its comments taken out.
    visible: Vec<String>,
    comments: Vec<Comment>,
    /// Inside a code fence, or its fence lines.
    fenced: Vec<bool>,
    body: usize,
}

/// Where the text proper begins: after a `---` ... `---` block at the very top, if there is one.
fn front_matter_end(lines: &[String]) -> usize {
    if lines.first().is_some_and(|l| l.trim_end() == "---")
        && let Some(close) = lines.iter().enumerate().skip(1).take(200).find(|(_, l)| matches!(l.trim_end(), "---" | "...")).map(|(n, _)| n)
    {
        return close + 1;
    }
    0
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

fn prepare(lines: &[String]) -> Prepared {
    let body = front_matter_end(lines);
    let mut visible = Vec::with_capacity(lines.len());
    let mut fenced = vec![false; lines.len()];
    let mut comments = Vec::new();
    let mut fence = false;
    // An open comment: where it started, whether its start was alone on its line, and its words so far.
    let mut open: Option<(usize, bool, String)> = None;
    for (n, line) in lines.iter().enumerate() {
        if n < body {
            visible.push(String::new());
            continue;
        }
        if open.is_none() && is_fence(line) {
            fence = !fence;
            fenced[n] = true;
            visible.push(line.clone());
            continue;
        }
        if fence {
            fenced[n] = true;
            visible.push(line.clone());
            continue;
        }
        let mut rest = String::new();
        let mut at = 0;
        while at < line.len() {
            if let Some((start, alone, text)) = &mut open {
                match line[at..].find("-->") {
                    Some(close) => {
                        text.push_str(&line[at..at + close]);
                        at += close + 3;
                        let (key, value) = split_comment(text);
                        comments.push(Comment { start: *start, end: n, standalone: *alone, key, value });
                        open = None;
                    }
                    None => {
                        text.push_str(&line[at..]);
                        text.push('\n');
                        at = line.len();
                    }
                }
            } else {
                match line[at..].find("<!--") {
                    Some(from) => {
                        rest.push_str(&line[at..at + from]);
                        open = Some((n, rest.trim().is_empty(), String::new()));
                        at += from + 4;
                    }
                    None => {
                        rest.push_str(&line[at..]);
                        at = line.len();
                    }
                }
            }
        }
        // A comment that ends on this line with words after it isn't on lines of its own.
        if let Some(last) = comments.last_mut()
            && last.end == n
            && !rest.trim().is_empty()
        {
            last.standalone = false;
        }
        visible.push(rest);
    }
    // A comment never closed runs to the end, taking its words with it.
    if let Some((start, alone, text)) = open {
        let (key, value) = split_comment(&text);
        comments.push(Comment { start, end: lines.len().saturating_sub(1), standalone: alone, key, value });
    }
    Prepared { visible, comments, fenced, body }
}

fn split_comment(text: &str) -> (String, String) {
    match text.split_once(':') {
        Some((key, value)) => (key.trim().to_lowercase(), value.trim().to_string()),
        None => (text.trim().to_lowercase(), String::new()),
    }
}

/// A scene break: three or more asterisks with nothing else but spaces, or a lone `#`.
pub fn is_break(line: &str) -> bool {
    let t = line.trim();
    t == "#" || (t.chars().filter(|c| *c == '*').count() >= 3 && t.chars().all(|c| c == '*' || c == ' '))
}

fn heading(line: &str, level: usize) -> Option<&str> {
    let t = line.trim();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if hashes != level {
        return None;
    }
    let rest = &t[hashes..];
    (rest.starts_with(' ') && !rest.trim().is_empty()).then(|| rest.trim().trim_end_matches('#').trim())
}

fn is_heading(line: &str) -> bool {
    let t = line.trim_start();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&hashes) && t[hashes..].starts_with(' ')
}

/// The words of a line of Markdown: what's left once its markup is gone. Headings and link addresses aren't words.
pub fn line_words(line: &str) -> usize {
    let mut t = line.trim_start();
    if is_heading(t) || is_break(t) {
        return 0;
    }
    while let Some(rest) = t.strip_prefix('>') {
        t = rest.trim_start();
    }
    // A link's definition ([name]: address) has no words of the text's.
    if t.starts_with('[') && t.contains("]:") && !t.contains(' ') {
        return 0;
    }
    let cleaned = strip_links_and_tags(t);
    cleaned.split_whitespace().filter(|token| token.chars().any(char::is_alphanumeric)).count()
}

/// `![alt](address)` and `<tags>` go, `[text](address)` is left as its text.
fn strip_links_and_tags(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '!' if chars.get(i + 1) == Some(&'[') => {
                if let Some(end) = link_end(&chars, i + 1) {
                    i = end;
                    continue;
                }
                out.push('!');
            }
            '[' => {
                if let Some(end) = link_end(&chars, i) {
                    // Keep the text between the brackets.
                    let close = (i + 1..end).find(|&k| chars[k] == ']' && chars.get(k + 1) == Some(&'(')).unwrap_or(i);
                    out.extend(&chars[i + 1..close]);
                    out.push(' ');
                    i = end;
                    continue;
                }
                out.push('[');
            }
            '<' => {
                if let Some(close) = (i + 1..chars.len()).find(|&k| chars[k] == '>').filter(|&k| chars[i + 1..k].iter().all(|c| !c.is_whitespace() || *c == ' ') && k > i + 1 && (chars[i + 1].is_alphabetic() || chars[i + 1] == '/')) {
                    out.push(' ');
                    i = close + 1;
                    continue;
                }
                out.push('<');
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// For a `[` at `at`: one past the `)` of `[text](address)`, if it is one.
fn link_end(chars: &[char], at: usize) -> Option<usize> {
    let close = (at + 1..chars.len()).find(|&k| chars[k] == ']')?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    (close + 2..chars.len()).find(|&k| chars[k] == ')').map(|k| k + 1)
}

/// The words of a whole text.
#[cfg(test)]
pub fn markdown_words(text: &str) -> usize {
    parse_chapter(text).words
}

pub fn split_lines(text: &str) -> (Vec<String>, &'static str) {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    (text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect(), eol)
}

pub fn join_lines(lines: &[String], eol: &str) -> String {
    lines.join(eol)
}

#[cfg(test)]
pub fn parse_chapter(text: &str) -> Chapter {
    parse_lines(&split_lines(text).0)
}

struct Open {
    start: usize,
    header: Header,
    heading_title: String,
    insert_at: usize,
    content: bool,
}

pub fn parse_lines(lines: &[String]) -> Chapter {
    let p = prepare(lines);
    let seen = |n: usize| p.visible[n].trim().to_string();
    // The title: the first `# ` before any scene starts.
    let mut chapter = Chapter::default();
    for (n, fenced) in p.fenced.iter().enumerate().skip(p.body) {
        if *fenced {
            continue;
        }
        let t = seen(n);
        if is_break(&t) || heading(&t, 2).is_some() {
            break;
        }
        if let Some(title) = heading(&t, 1) {
            chapter.title = title.to_string();
            chapter.title_line = Some(n);
            break;
        }
    }
    let first_start = chapter.title_line.map_or(p.body, |t| t + 1);
    let mut scenes: Vec<Open> = Vec::new();
    let mut cur = Open { start: first_start, header: Header::None, heading_title: String::new(), insert_at: first_start, content: false };
    for (n, fenced) in p.fenced.iter().enumerate().skip(first_start) {
        if *fenced {
            cur.content = true;
            continue;
        }
        let t = seen(n);
        if is_break(&t) {
            if !cur.content && cur.header == Header::Break {
                continue;
            }
            if !cur.content && cur.header == Header::None && scenes.is_empty() {
                cur.header = Header::Break;
                cur.insert_at = n + 1;
                continue;
            }
            scenes.push(std::mem::replace(&mut cur, Open { start: n, header: Header::Break, heading_title: String::new(), insert_at: n + 1, content: false }));
        } else if let Some(title) = heading(&t, 2) {
            if !cur.content && matches!(cur.header, Header::None | Header::Break) && cur.heading_title.is_empty() {
                if cur.header == Header::None {
                    cur.header = Header::Heading;
                }
                cur.heading_title = title.to_string();
                cur.insert_at = n + 1;
            } else {
                scenes.push(std::mem::replace(&mut cur, Open { start: n, header: Header::Heading, heading_title: title.to_string(), insert_at: n + 1, content: false }));
            }
        } else if !t.is_empty() {
            cur.content = true;
        }
    }
    scenes.push(cur);
    let count = scenes.len();
    for (index, open) in scenes.iter().enumerate() {
        let end = if index + 1 < count { scenes[index + 1].start } else { lines.len() };
        let mut scene = Scene { start: open.start, end, insert_at: open.insert_at, header: open.header, title: open.heading_title.clone(), synopsis: String::new(), note: String::new(), status: Status::ToDo, label: String::new(), words: 0 };
        for n in open.start..end {
            if !p.fenced[n] {
                scene.words += line_words(&p.visible[n]);
            }
        }
        for c in p.comments.iter().filter(|c| c.start >= open.start && c.start < end) {
            match c.key.as_str() {
                "synopsis" if scene.synopsis.is_empty() => scene.synopsis = c.value.clone(),
                "note" if scene.note.is_empty() => scene.note = c.value.clone(),
                "status" => {
                    if let Some(status) = Status::parse(&c.value).filter(|_| scene.status == Status::ToDo) {
                        scene.status = status;
                    }
                }
                "label" if scene.label.is_empty() => scene.label = c.value.to_lowercase(),
                _ => {}
            }
        }
        if scene.title.is_empty() {
            let first = (open.start..end).filter(|&n| !p.fenced[n]).map(&seen).find(|t| !t.is_empty() && !is_break(t) && !is_heading(t));
            scene.title = first.map(|t| first_words(&t, 6)).unwrap_or_default();
        }
        chapter.words += scene.words;
        chapter.scenes.push(scene);
    }
    chapter
}

/// The first few words of a line, with its markup gone, and an ellipsis if there were more.
fn first_words(line: &str, most: usize) -> String {
    let cleaned = strip_links_and_tags(line);
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let shown: Vec<&str> = words.iter().take(most).copied().collect();
    let text = shown.join(" ").trim_matches(|c: char| c == '*' || c == '_' || c == '`').to_string();
    if words.len() > most { format!("{text}\u{2026}") } else { text }
}

/// A chapter as it prints: its title, its words, and the lines of its text with the front matter, the notes (HTML
/// comments) and its own title heading left out. Scene breaks and `## ` headings are still in the lines, for the
/// compiler to turn into its own scene breaks.
pub struct Printable {
    pub title: String,
    pub words: usize,
    pub lines: Vec<String>,
}

pub fn printable(lines: &[String]) -> Printable {
    let p = prepare(lines);
    let chapter = parse_lines(lines);
    let start = chapter.title_line.map_or(p.body, |t| t + 1);
    Printable { title: chapter.title, words: chapter.words, lines: p.visible.into_iter().skip(start).collect() }
}

/// Whether a line opens or closes a code fence.
pub fn fence_line(line: &str) -> bool {
    is_fence(line)
}

/// The `## ` heading's words, if the line is one.
pub fn scene_heading(line: &str) -> Option<&str> {
    heading(line, 2)
}

// ---------- Changing a chapter ----------

fn is_comment_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("<!--") && t.ends_with("-->")
}

/// Puts a note of a scene (`synopsis`, `note`, `status` or `label`) in its chapter, in place of the one it has, or
/// takes it out when `value` is empty. Returns false if there's no such scene.
pub fn set_field(lines: &mut Vec<String>, scene: usize, key: &str, value: &str) -> bool {
    let p = prepare(lines);
    let chapter = parse_lines(lines);
    let Some(target) = chapter.scenes.get(scene) else {
        return false;
    };
    let value = value.replace("-->", "->");
    let value = if key == "note" { value.trim().replace('\r', "") } else { value.split_whitespace().collect::<Vec<_>>().join(" ") };
    // Take the ones on lines of their own out, from the end so the lines stay where they are.
    let mut gone: Vec<(usize, usize)> = p.comments.iter().filter(|c| c.key == key && c.standalone && c.start >= target.start && c.start < target.end).map(|c| (c.start, c.end)).collect();
    gone.sort();
    let mut insert_at = target.insert_at;
    for (start, end) in gone.iter().rev() {
        lines.drain(*start..=*end);
        if *start < insert_at {
            insert_at -= end - start + 1;
        }
    }
    if value.is_empty() {
        return true;
    }
    // After the notes already there, so they stay in the order they were put.
    while insert_at < lines.len() && is_comment_line(&lines[insert_at]) {
        insert_at += 1;
    }
    let written: Vec<String> = format!("<!-- {key}: {value} -->").split('\n').map(str::to_string).collect();
    let at = insert_at.min(lines.len());
    lines.splice(at..at, written);
    true
}

/// Gives the chapter a new title in its `# ` heading, making one if it has none.
pub fn set_title(lines: &mut Vec<String>, title: &str) {
    let chapter = parse_lines(lines);
    let heading = format!("# {}", title.trim());
    match chapter.title_line {
        Some(n) => lines[n] = heading,
        None => {
            let body = front_matter_end(lines);
            lines.splice(body..body, [heading, String::new()]);
        }
    }
}

/// Moves a scene (chapter, scene) to a place in a chapter (chapter, scene's number as it was before the move: the
/// scene is put before the one with that number, or at the end if it's the count), as the lines of every chapter
/// that changes. None if it would stay where it is.
pub fn move_scene(chapters: &[Vec<String>], from: (usize, usize), to: (usize, usize)) -> Option<Vec<(usize, Vec<String>)>> {
    let source = chapters.get(from.0)?;
    let parsed = parse_lines(source);
    let moved = parsed.scenes.get(from.1)?.clone();
    let dest_parsed = if to.0 == from.0 { parsed.clone() } else { parse_lines(chapters.get(to.0)?) };
    if to.0 == from.0 && (to.1 == from.1 || to.1 == from.1 + 1) {
        return None;
    }
    if to.1 > dest_parsed.scenes.len() {
        return None;
    }
    let mut block: Vec<String> = source[moved.start..moved.end].to_vec();
    if moved.header == Header::None {
        block.insert(0, String::new());
        block.insert(0, "* * *".to_string());
    }
    while block.last().is_some_and(|l| l.trim().is_empty()) {
        block.pop();
    }
    block.push(String::new());
    // Where it goes, in the destination's own lines as they are now.
    let dest = &chapters[to.0];
    let headless_after = dest_parsed.scenes.get(to.1).is_some_and(|s| s.header == Header::None);
    let mut at = dest_parsed.scenes.get(to.1).map_or(dest.len(), |s| s.start);
    // Before a first scene with no break, after the blank line that follows the chapter's title.
    if headless_after && dest.get(at).is_some_and(|l| l.trim().is_empty()) {
        at += 1;
    }
    let mut result: Vec<String> = Vec::with_capacity(dest.len() + block.len() + 2);
    let same = to.0 == from.0;
    let base: &Vec<String> = if same { source } else { dest };
    for (n, line) in base.iter().enumerate() {
        if n == at {
            result.extend(block.iter().cloned());
            if headless_after {
                result.push("* * *".to_string());
                // The old first scene's notes stay against its break.
                if !is_comment_line(line) {
                    result.push(String::new());
                }
            }
        }
        if same && n >= moved.start && n < moved.end {
            continue;
        }
        result.push(line.clone());
    }
    if at >= base.len() {
        // At the end: a blank line first, so the break isn't stuck to the text above.
        if result.last().is_some_and(|l| !l.trim().is_empty()) {
            result.push(String::new());
        }
        result.extend(block.iter().cloned());
        while result.len() > 1 && result.last().is_some_and(|l| l.trim().is_empty()) && result[result.len() - 2].trim().is_empty() {
            result.pop();
        }
    }
    let mut changed = Vec::new();
    if same {
        changed.push((to.0, normalized(result)));
    } else {
        let mut rest = source.clone();
        rest.drain(moved.start..moved.end);
        changed.push((from.0, normalized(rest)));
        changed.push((to.0, normalized(result)));
    }
    Some(changed)
}

/// A chapter whose first scene starts with a scene break has the break taken out: a break is between scenes.
fn normalized(mut lines: Vec<String>) -> Vec<String> {
    let chapter = parse_lines(&lines);
    if let Some(first) = chapter.scenes.first()
        && first.header == Header::Break
        && let Some(at) = (first.start..first.insert_at.min(lines.len())).find(|&n| is_break(&lines[n]))
    {
        lines.remove(at);
    }
    lines
}

// ---------- Goals and days ----------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Goals {
    /// Words for the whole draft.
    pub draft: Option<usize>,
    /// The day the draft is due, `2027-03-01`.
    pub deadline: Option<String>,
    /// Words to write in a day.
    pub daily: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub date: String,
    /// The manuscript's words when the day began.
    pub start: i64,
    /// The words it has gained since (fewer, if some were cut).
    pub written: i64,
}

pub fn parse_date(text: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()
}

pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

// ---------- The manuscript ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Manuscript {
    pub root: PathBuf,
    pub title: String,
    /// The chapters in order, as paths from the root with `/` between.
    pub chapters: Vec<String>,
    pub goals: Goals,
    pub days: Vec<Day>,
    /// What else the file said, kept as it was.
    rest: Map<String, Value>,
}

/// A character's or a place's note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Character,
    Place,
}

impl NoteKind {
    pub fn folder(self) -> &'static str {
        match self {
            NoteKind::Character => CHARACTERS_FOLDER,
            NoteKind::Place => PLACES_FOLDER,
        }
    }

    fn template(self, name: &str) -> String {
        use crate::i18n::tr;
        match self {
            NoteKind::Character => format!("# {name}\n\n**{}:** \n\n**{}:** \n\n**{}:** \n", tr("Role"), tr("Description"), tr("First appearance")),
            NoteKind::Place => format!("# {name}\n\n**{}:** \n\n**{}:** \n\n**{}:** \n", tr("Kind"), tr("Description"), tr("First appearance")),
        }
    }
}

/// A name made fit to be a file's: nothing a file system won't have, and no dot at the front.
pub fn file_stem(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { ' ' } else { c }).collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('.').to_string()
}

/// A chapter's place in the order file once its title has changed: the same folder, any number at the front of the
/// file's name kept, then the new title as a file name.
pub fn renamed_rel(rel: &str, title: &str) -> String {
    let (folder, file) = rel.rsplit_once('/').map_or(("", rel), |(f, n)| (f, n));
    let (stem, ending) = file.rsplit_once('.').unwrap_or((file, "md"));
    let digits = stem.chars().take_while(char::is_ascii_digit).count();
    let prefix = if digits > 0 && stem[digits..].starts_with(['-', '_', ' ']) { &stem[..digits + 1] } else { "" };
    let name = format!("{prefix}{}.{ending}", slug(title));
    if folder.is_empty() { name } else { format!("{folder}/{name}") }
}

/// A chapter's file name from its title: `chapter-one` style, in lower case.
fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "chapter".to_string() } else { out }
}

fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

impl Manuscript {
    /// Whether a folder is a manuscript: it has the order file.
    /// What Compile last used for this book, kept in the order file under `compile` (for the compiler to read).
    pub fn compile_settings(&self) -> Option<&Value> {
        self.rest.get("compile")
    }

    pub fn set_compile_settings(&mut self, value: Value) {
        self.rest.insert("compile".into(), value);
    }

    pub fn is_manuscript(root: &Path) -> bool {
        root.join(ORDER_FILE).is_file()
    }

    pub fn new(root: &Path, title: &str) -> Self {
        Manuscript { root: root.to_path_buf(), title: title.to_string(), chapters: Vec::new(), goals: Goals::default(), days: Vec::new(), rest: Map::new() }
    }

    pub fn load(root: &Path) -> Result<Self, String> {
        let file = root.join(ORDER_FILE);
        let text = std::fs::read_to_string(&file).map_err(|e| crate::i18n::tf!("Couldn't read {}.\n\n{e}", file.display()))?;
        let value: Value = serde_json::from_str(&text).map_err(|e| crate::i18n::tf!("{} isn't readable.\n\n{e}", file.display()))?;
        let Value::Object(mut map) = value else {
            return Err(crate::i18n::tf!("{} isn't a manuscript's order file.", file.display()));
        };
        let take_str = |map: &mut Map<String, Value>, key: &str| map.remove(key).and_then(|v| v.as_str().map(str::to_string));
        let title = take_str(&mut map, "title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| root.file_name().map_or_else(|| "Manuscript".to_string(), |n| n.to_string_lossy().into_owned()));
        map.remove("format");
        map.remove("version");
        let chapters = match map.remove("chapters") {
            Some(Value::Array(list)) => list.into_iter().filter_map(|v| v.as_str().map(|s| s.replace('\\', "/"))).collect(),
            _ => Vec::new(),
        };
        let mut goals = Goals::default();
        if let Some(Value::Object(g)) = map.remove("goals") {
            goals.draft = g.get("draft_words").and_then(Value::as_u64).map(|n| n as usize);
            goals.daily = g.get("daily_words").and_then(Value::as_u64).map(|n| n as usize);
            goals.deadline = g.get("deadline").and_then(Value::as_str).map(str::to_string).filter(|d| parse_date(d).is_some());
        }
        let mut days = Vec::new();
        if let Some(Value::Array(list)) = map.remove("days") {
            for d in list {
                if let Some(date) = d.get("date").and_then(Value::as_str) {
                    days.push(Day { date: date.to_string(), start: d.get("start").and_then(Value::as_i64).unwrap_or(0), written: d.get("written").and_then(Value::as_i64).unwrap_or(0) });
                }
            }
        }
        Ok(Manuscript { root: root.to_path_buf(), title, chapters, goals, days, rest: map })
    }

    pub fn to_json(&self) -> String {
        let mut map = Map::new();
        map.insert("format".into(), json!(FORMAT));
        map.insert("version".into(), json!(1));
        map.insert("title".into(), json!(self.title));
        map.insert("chapters".into(), json!(self.chapters));
        let mut goals = Map::new();
        if let Some(n) = self.goals.draft {
            goals.insert("draft_words".into(), json!(n));
        }
        if let Some(d) = &self.goals.deadline {
            goals.insert("deadline".into(), json!(d));
        }
        if let Some(n) = self.goals.daily {
            goals.insert("daily_words".into(), json!(n));
        }
        map.insert("goals".into(), Value::Object(goals));
        let days: Vec<Value> = self.days.iter().map(|d| json!({"date": d.date, "start": d.start, "written": d.written})).collect();
        map.insert("days".into(), Value::Array(days));
        for (k, v) in &self.rest {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default() + "\n"
    }

    pub fn save(&self) -> Result<(), String> {
        let file = self.root.join(ORDER_FILE);
        let text = self.to_json();
        if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
            return Ok(());
        }
        crate::codec::write_file(&file, text.as_bytes()).map_err(|e| crate::i18n::tf!("Couldn't save {}.\n\n{e}", file.display()))
    }

    /// Makes a manuscript in a folder: the order file, a first chapter, and the two folders of notes.
    pub fn create(root: &Path, title: &str) -> Result<Self, String> {
        if Self::is_manuscript(root) {
            return Err(crate::i18n::tf!("{} is a manuscript already.", root.display()));
        }
        std::fs::create_dir_all(root.join(CHAPTERS_FOLDER)).map_err(|e| crate::i18n::tf!("Couldn't make {}.\n\n{e}", root.display()))?;
        for folder in [CHARACTERS_FOLDER, PLACES_FOLDER] {
            std::fs::create_dir_all(root.join(folder)).map_err(|e| e.to_string())?;
        }
        let mut manuscript = Manuscript::new(root, title);
        manuscript.add_chapter(crate::i18n::tr("Chapter one"))?;
        manuscript.save()?;
        Ok(manuscript)
    }

    pub fn chapter_path(&self, rel: &str) -> PathBuf {
        rel.split('/').fold(self.root.clone(), |p, part| p.join(part))
    }

    /// The path from the root, as the order file writes it, if the file is in the manuscript's folder.
    pub fn rel_of(&self, path: &Path) -> Option<String> {
        let rest = path.strip_prefix(&self.root).ok()?;
        Some(rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
    }

    pub fn chapter_index(&self, path: &Path) -> Option<usize> {
        let rel = self.rel_of(path)?;
        self.chapters.iter().position(|c| *c == rel)
    }

    /// A file name for a chapter that nothing has.
    fn free_chapter_file(&self, title: &str) -> String {
        let number = self.chapters.len() + 1;
        let base = format!("{number:02}-{}", slug(title));
        let mut name = format!("{CHAPTERS_FOLDER}/{base}.md");
        let mut extra = 2;
        while self.chapter_path(&name).exists() || self.chapters.contains(&name) {
            name = format!("{CHAPTERS_FOLDER}/{base}-{extra}.md");
            extra += 1;
        }
        name
    }

    /// A new chapter at the end, a file with its title in it. Returns its place in the order file.
    pub fn add_chapter(&mut self, title: &str) -> Result<String, String> {
        let title = title.trim();
        let rel = self.free_chapter_file(title);
        let path = self.chapter_path(&rel);
        std::fs::create_dir_all(path.parent().unwrap_or(&self.root)).map_err(|e| e.to_string())?;
        let eol = if cfg!(windows) { "\r\n" } else { "\n" };
        let text = format!("# {title}{eol}{eol}");
        std::fs::write(&path, text).map_err(|e| crate::i18n::tf!("Couldn't make {}.\n\n{e}", path.display()))?;
        self.chapters.push(rel.clone());
        Ok(rel)
    }

    /// The Markdown files in the folder that the order doesn't list, outside the notes' folders and hidden ones.
    pub fn unlisted(&self) -> Vec<String> {
        let mut found = Vec::new();
        self.scan(&self.root.clone(), &mut found, 0);
        found.sort();
        found.retain(|rel| !self.chapters.contains(rel));
        found
    }

    fn scan(&self, folder: &Path, found: &mut Vec<String>, depth: usize) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                if depth == 0 && (name == CHARACTERS_FOLDER || name == PLACES_FOLDER) || depth > 3 {
                    continue;
                }
                self.scan(&path, found, depth + 1);
            } else if is_markdown(&path)
                && let Some(rel) = self.rel_of(&path)
                && !(depth == 0 && name.eq_ignore_ascii_case("readme.md"))
            {
                found.push(rel);
            }
        }
    }

    /// Puts a chapter that's in the folder into the order, at the end.
    pub fn adopt(&mut self, rel: &str) {
        if !self.chapters.iter().any(|c| c == rel) {
            self.chapters.push(rel.to_string());
        }
    }

    /// Moves a chapter to a place in the order, as the number it has before the move, or the count for the end.
    pub fn move_chapter(&mut self, from: usize, slot: usize) -> bool {
        if from >= self.chapters.len() || slot > self.chapters.len() || slot == from || slot == from + 1 {
            return false;
        }
        let chapter = self.chapters.remove(from);
        self.chapters.insert(if slot > from { slot - 1 } else { slot }, chapter);
        true
    }

    /// The notes in a folder, by name.
    pub fn notes(&self, kind: NoteKind) -> Vec<Note> {
        let folder = self.root.join(kind.folder());
        let mut notes: Vec<Note> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_markdown(p))
            .filter_map(|p| p.file_stem().map(|s| Note { name: s.to_string_lossy().into_owned(), path: p.clone() }))
            .collect();
        notes.sort_by_key(|n| n.name.to_lowercase());
        notes
    }

    /// A new note from the short template. Returns its file.
    pub fn new_note(&self, kind: NoteKind, name: &str) -> Result<PathBuf, String> {
        let stem = file_stem(name);
        if stem.is_empty() {
            return Err(crate::i18n::tr("A note needs a name.").to_string());
        }
        let folder = self.root.join(kind.folder());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!("{stem}.md"));
        if path.exists() {
            return Err(crate::i18n::tf!("There's already a note called {stem}."));
        }
        let eol = if cfg!(windows) { "\r\n" } else { "\n" };
        let text = kind.template(name.trim()).replace('\n', eol);
        std::fs::write(&path, text).map_err(|e| crate::i18n::tf!("Couldn't make {}.\n\n{e}", path.display()))?;
        Ok(path)
    }

    // ----- Goals -----

    /// Counts a day: begins today's if the date has moved on, and sets what's been written. Returns how many words
    /// have been written today (never below nothing), and whether the days changed.
    pub fn count_day(&mut self, total: usize, today: &str) -> (usize, bool) {
        let total = total as i64;
        let mut changed = false;
        if self.days.last().is_none_or(|d| d.date != today) {
            self.days.push(Day { date: today.to_string(), start: total, written: 0 });
            let extra = self.days.len().saturating_sub(MOST_DAYS);
            self.days.drain(..extra);
            changed = true;
        }
        let day = self.days.last_mut().expect("a day was just made");
        let written = total - day.start;
        if day.written != written {
            day.written = written;
            changed = true;
        }
        (written.max(0) as usize, changed)
    }

    /// Words a day, from today to the deadline (today counting), that finish the draft: None with no draft goal or
    /// no deadline, or when it's done or the day has gone by.
    pub fn needed_per_day(&self, total: usize, today: &str) -> Option<usize> {
        let draft = self.goals.draft?;
        let deadline = parse_date(self.goals.deadline.as_deref()?)?;
        let today = parse_date(today)?;
        let days = (deadline - today).num_days() + 1;
        if days < 1 || total >= draft {
            return None;
        }
        Some((draft - total).div_ceil(days as usize))
    }

    /// "1,240 of 2,000 today, 48,300 of 90,000", for the status bar.
    pub fn status_text(&self, total: usize, written: usize) -> String {
        use crate::i18n::tf;
        let n = |v: usize| thousands(v as i64);
        let today = match self.goals.daily {
            Some(goal) => tf!("{} of {} today", n(written), n(goal)),
            None => tf!("{} today", n(written)),
        };
        let draft = match self.goals.draft {
            Some(goal) => tf!("{} of {}", n(total), n(goal)),
            None => tf!("{} words", n(total)),
        };
        format!("{today}, {draft}")
    }
}

#[cfg(test)]
#[path = "manuscript_tests.rs"]
mod tests;

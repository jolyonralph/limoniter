//! Fountain, the plain-text screenplay format (fountain.io/syntax): reading all of it into a `Script`, writing a
//! `Script` back out, the scene navigator's and the characters' lists, emphasis, and the decisions the editor makes
//! as a script is typed (what Tab and Enter do, and which lines are typed in capitals).
//!
//! Nothing here draws anything or touches a window: the editor's side is in `text_buffer/screenplay.rs` and the
//! panel's in `panels.rs`.
//!
//! Where the syntax leaves room, the choices made are these. A scene heading that is followed directly by a line
//! (no blank line) is still a heading, as it's what the writer meant and the alternative is a character called
//! `INT. HOUSE - DAY`. Notes inside a line (`[[like this]]`) are taken out of the element's text, as they're not
//! printed; a note on a line of its own, with blank lines round it, is an element of its own (`Kind::Note`). Text
//! between `/*` and `*/` (the boneyard) is not there at all, however many blocks it crosses.

use crate::screenplay::{Element, Kind, Script};
use std::collections::HashMap;
use std::sync::Arc;

/// What File, New as, Creative writing, Screenplay (Fountain) starts with: a title page and a short scene to write over.
pub const STARTER: &str = "Title: Untitled screenplay\nCredit: Written by\nAuthor: Your name\nDraft date: \n\n===\n\n# Act One\n\n= What happens here, in a sentence.\n\nINT. KITCHEN - MORNING\n\nSunlight on a table set for two. MARY (30s) pours tea, and doesn't look up.\n\nMARY\n(quietly)\nYou're late.\n\nTOM\nI know. I'm sorry.\n\n[[Tab on an empty line starts a character; Enter after dialogue starts action.]]\n\nCUT TO:\n\nEXT. GARDEN - DAY\n\nTom waits by the gate, hat in his hands.\n";

// ---------------------------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------------------------

/// A line of the script as it is once the boneyard and the notes are out.
struct Ln {
    /// Its place in the text, counting from 0.
    no: usize,
    text: String,
    /// The note, if the line is only a note with blank lines round it.
    note: Option<String>,
    /// The revision named in a `[[rev: Blue]]` note on the line (see `screenplay_revise`).
    rev: Option<String>,
}

/// Takes the boneyard out. A line that is nothing but boneyard disappears altogether, so that a boneyard between two
/// lines of action doesn't split them.
fn without_boneyard(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut inside = false;
    for (no, line) in text.lines().enumerate() {
        let mut kept = String::new();
        let mut rest = line;
        let mut touched = inside;
        loop {
            if inside {
                match rest.find("*/") {
                    Some(at) => {
                        rest = &rest[at + 2..];
                        inside = false;
                    }
                    None => break,
                }
            } else {
                match rest.find("/*") {
                    Some(at) => {
                        kept.push_str(&rest[..at]);
                        rest = &rest[at + 2..];
                        inside = true;
                        touched = true;
                    }
                    None => {
                        kept.push_str(rest);
                        break;
                    }
                }
            }
        }
        if touched && kept.trim().is_empty() {
            continue;
        }
        out.push((no, kept));
    }
    out
}

/// Joins two pieces of a line that had a note between them, keeping one space where there were two.
fn join_round_note(before: &str, after: &str) -> String {
    if before.ends_with(' ') && after.starts_with(' ') {
        format!("{before}{}", &after[1..])
    } else {
        format!("{before}{after}")
    }
}

/// Takes the notes out, those across several lines too (a note can't hold a blank line). A line that is only a
/// note is kept as one, with its text, for `isolated_notes` to sort out.
fn without_notes(lines: Vec<(usize, String)>) -> Vec<Ln> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let (no, line) = (&lines[i].0, lines[i].1.clone());
        if !line.contains("[[") {
            out.push(Ln { no: *no, text: line, note: None, rev: None });
            i += 1;
            continue;
        }
        // Work along the line, taking each note that closes.
        let mut text = String::new();
        let mut notes: Vec<String> = Vec::new();
        let mut rest = line.as_str();
        let mut last = i;
        'line: loop {
            let Some(open) = rest.find("[[") else {
                text = join_round_note(&text, rest);
                break;
            };
            let before = &rest[..open];
            let inner = &rest[open + 2..];
            if let Some(close) = inner.find("]]") {
                notes.push(inner[..close].trim().to_string());
                text = join_round_note(&text, before);
                rest = &inner[close + 2..];
                // Nothing before it, so the next piece's spaces are not a gap.
                if text.is_empty() {
                    rest = rest.trim_start();
                }
                continue;
            }
            // It goes on to later lines, if one closes it before a blank line.
            let mut gathered = vec![inner.trim().to_string()];
            let mut j = i + 1;
            while j < lines.len() && !lines[j].1.trim().is_empty() {
                if let Some(close) = lines[j].1.find("]]") {
                    gathered.push(lines[j].1[..close].trim().to_string());
                    notes.push(gathered.iter().filter(|g| !g.is_empty()).cloned().collect::<Vec<_>>().join("\n"));
                    text = join_round_note(&text, before);
                    // The rest of the closing line carries on from here.
                    last = j;
                    let tail = lines[j].1[close + 2..].to_string();
                    let (merged, more_notes) = {
                        let mut again = without_notes(vec![(lines[j].0, tail)]);
                        let one = again.pop();
                        (one.as_ref().map(|l| l.text.clone()).unwrap_or_default(), one.and_then(|l| l.note))
                    };
                    text = join_round_note(&text, &merged);
                    notes.extend(more_notes);
                    break 'line;
                }
                gathered.push(lines[j].1.trim().to_string());
                j += 1;
            }
            // Never closed: the brackets are only text.
            text = join_round_note(&text, &rest[..open + 2]);
            rest = inner;
        }
        i = last + 1;
        // A revision's mark is a note of its own kind: it belongs to the line, and isn't a note to read.
        let rev = notes.iter().rev().find_map(|n| n.strip_prefix("rev:")).map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        notes.retain(|n| !n.starts_with("rev:"));
        let note = (!notes.is_empty() && text.trim().is_empty()).then(|| notes.join("\n"));
        out.push(Ln { no: *no, text: if note.is_some() { String::new() } else { text }, note, rev });
    }
    out
}

/// Keeps the notes that stand alone, between blank lines, and drops the ones inside a block of lines.
fn isolated_notes(lines: Vec<Ln>) -> Vec<Ln> {
    let plain_blank = |l: &Ln| l.note.is_none() && l.text.trim().is_empty();
    let mut keep = vec![true; lines.len()];
    for i in 0..lines.len() {
        if lines[i].note.is_none() {
            continue;
        }
        let before = lines[..i].iter().rev().find(|l| l.note.is_none()).is_none_or(plain_blank);
        let after = lines[i + 1..].iter().find(|l| l.note.is_none()).is_none_or(plain_blank);
        keep[i] = before && after;
    }
    lines.into_iter().zip(keep).filter_map(|(l, k)| k.then_some(l)).collect()
}

fn prepare(text: &str) -> Vec<Ln> {
    isolated_notes(without_notes(without_boneyard(text)))
}

/// Whether a line is in capitals: it has a letter and nothing in lower case, not counting what's in brackets after
/// the name (`MARY (cont'd)`).
fn is_capitals(line: &str) -> bool {
    let name = line.split('(').next().unwrap_or(line);
    name.chars().any(char::is_alphabetic) && !name.chars().any(char::is_lowercase)
}

/// A scene heading in the usual way: INT, EXT, EST, INT./EXT, INT/EXT or I/E, then a full stop or a space.
fn is_natural_heading(line: &str) -> bool {
    let lower = line.trim_start().to_lowercase();
    ["int./ext", "int/ext", "i/e", "int", "ext", "est"].iter().any(|p| lower.strip_prefix(p).is_some_and(|rest| rest.starts_with(['.', ' ', '\t'])))
}

fn is_forced_heading(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with('.') && !t.starts_with("..")
}

/// A scene heading's number at its end (`#12A#`), taken off.
fn scene_number(heading: &str) -> (String, Option<String>) {
    let trimmed = heading.trim_end();
    if let Some(body) = trimmed.strip_suffix('#')
        && let Some(at) = body.rfind('#')
        && !body[at + 1..].is_empty()
        && body[at + 1..].chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.'))
        && body[..at].ends_with([' ', '\t'])
    {
        return (body[..at].trim_end().to_string(), Some(body[at + 1..].to_string()));
    }
    (trimmed.to_string(), None)
}

/// A character's cue: the name as written (with any extension), and whether it's the second speaker of dual dialogue.
fn character_cue(line: &str) -> Option<(&str, bool)> {
    let t = line.trim();
    let (forced, body) = match t.strip_prefix('@') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, t),
    };
    let (body, dual) = match body.strip_suffix('^') {
        Some(rest) => (rest.trim_end(), true),
        None => (body, false),
    };
    (!body.is_empty() && (forced || is_capitals(body))).then_some((body, dual))
}

fn is_transition_line(line: &str) -> bool {
    let t = line.trim();
    is_capitals(t) && t.ends_with("TO:")
}

fn is_parenthetical(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('(') && t.ends_with(')')
}

const TITLE_KEYS: [&str; 11] = ["title", "credit", "author", "authors", "source", "notes", "draft date", "date", "contact", "copyright", "revision"];

/// A title page's `Key: value` line.
fn title_key(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty() && !line.starts_with([' ', '\t']) && key.chars().all(|c| c.is_alphanumeric() || c == ' ')).then_some((key, value))
}

/// Whether the first lines are a title page: the first is a key that is one of the usual ones, or one written in
/// the usual way (not in capitals, which would be `FADE IN:`).
fn starts_with_title_page(lines: &[Ln]) -> bool {
    let Some(first) = lines.first() else { return false };
    match title_key(&first.text) {
        Some((key, _)) => TITLE_KEYS.contains(&key.to_lowercase().as_str()) || !is_capitals(key),
        None => false,
    }
}

/// Leading tabs are four spaces, as Fountain says, so that indented action keeps its shape.
fn expand_tabs(line: &str) -> String {
    let rest = line.trim_start_matches('\t');
    let tabs = line.len() - rest.len();
    format!("{}{}", " ".repeat(tabs * 4), rest.trim_end())
}

/// Reads a script written in Fountain.
pub fn parse(text: &str) -> Script {
    let ls = prepare(text);
    let mut script = Script::default();
    let mut i = 0;
    if starts_with_title_page(&ls) {
        while i < ls.len() && !ls[i].text.trim().is_empty() {
            if let Some((key, value)) = title_key(&ls[i].text) {
                script.title.push((key.to_string(), value.trim().to_string()));
            } else if let Some(last) = script.title.last_mut() {
                if !last.1.is_empty() {
                    last.1.push('\n');
                }
                last.1.push_str(ls[i].text.trim());
            }
            i += 1;
        }
    }
    let blank = |n: usize| n >= ls.len() || ls[n].text.trim().is_empty();
    while i < ls.len() {
        let no = ls[i].no;
        if let Some(note) = &ls[i].note {
            script.elements.push(Element::new(Kind::Note, note.clone(), no));
            i += 1;
            continue;
        }
        if blank(i) {
            i += 1;
            continue;
        }
        let line = ls[i].text.as_str();
        let trimmed = line.trim();
        let push = |script: &mut Script, kind: Kind, text: &str| script.elements.push(Element::new(kind, text, no));
        if trimmed.len() >= 3 && trimmed.chars().all(|c| c == '=') {
            push(&mut script, Kind::PageBreak, "");
        } else if let Some(rest) = trimmed.strip_prefix('#') {
            let depth = 1 + rest.chars().take_while(|&c| c == '#').count();
            push(&mut script, Kind::Section(depth.min(255) as u8), rest.trim_start_matches('#').trim());
        } else if let Some(rest) = trimmed.strip_prefix('=') {
            push(&mut script, Kind::Synopsis, rest.trim());
        } else if trimmed.starts_with('!') {
            // Action that would be taken for something else, forced.
            let first = line.trim_start().strip_prefix('!').unwrap_or(line);
            let mut text = vec![expand_tabs(first)];
            while !blank(i + 1) {
                i += 1;
                text.push(expand_tabs(&ls[i].text));
            }
            push(&mut script, Kind::Action, &text.join("\n"));
        } else if is_forced_heading(trimmed) || is_natural_heading(trimmed) {
            let heading = if is_forced_heading(trimmed) { &trimmed[1..] } else { trimmed };
            let (heading, number) = scene_number(heading.trim());
            let mut element = Element::new(Kind::SceneHeading, heading, no);
            element.scene_number = number;
            script.elements.push(element);
        } else if trimmed.len() >= 2 && trimmed.starts_with('>') && trimmed.ends_with('<') {
            push(&mut script, Kind::Centered, trimmed[1..trimmed.len() - 1].trim());
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            push(&mut script, Kind::Transition, rest.trim());
        } else if is_transition_line(trimmed) && blank(i + 1) {
            push(&mut script, Kind::Transition, trimmed);
        } else if let Some(rest) = trimmed.strip_prefix('~') {
            push(&mut script, Kind::Lyrics, rest.trim_start());
        } else if let Some((name, dual)) = character_cue(trimmed).filter(|_| !blank(i + 1)) {
            let mut element = Element::new(Kind::Character, name, no);
            element.dual = dual;
            script.elements.push(element);
            i += 1;
            // What they say: until a blank line, but two spaces on a line keep the speech going across it.
            while !blank(i) || (ls.get(i).is_some_and(|l| l.text == "  " && l.note.is_none()) && !blank(i + 1)) {
                let said = ls[i].text.trim();
                let at = ls[i].no;
                if said.is_empty() {
                    if let Some(last) = script.elements.last_mut().filter(|e| e.kind == Kind::Dialogue) {
                        last.text.push('\n');
                    }
                } else if let Some(song) = said.strip_prefix('~') {
                    let mut element = Element::new(Kind::Lyrics, song.trim_start(), at);
                    element.dual = dual;
                    script.elements.push(element);
                } else if is_parenthetical(said) {
                    let mut element = Element::new(Kind::Parenthetical, said, at);
                    element.dual = dual;
                    script.elements.push(element);
                } else {
                    match script.elements.last_mut() {
                        Some(last) if last.kind == Kind::Dialogue => {
                            last.text.push('\n');
                            last.text.push_str(said);
                        }
                        _ => {
                            let mut element = Element::new(Kind::Dialogue, said, at);
                            element.dual = dual;
                            script.elements.push(element);
                        }
                    }
                }
                i += 1;
            }
            continue;
        } else {
            // Action: its lines together until a blank line, with their indents.
            let mut text = vec![expand_tabs(line)];
            while !blank(i + 1) {
                i += 1;
                text.push(expand_tabs(&ls[i].text));
            }
            push(&mut script, Kind::Action, &text.join("\n"));
        }
        i += 1;
    }
    // A revision's mark belongs to the element that is on its line, or that began above it.
    for (no, name) in ls.iter().filter_map(|l| l.rev.as_ref().map(|r| (l.no, r))) {
        let at = script.elements.partition_point(|e| e.line <= no);
        if let Some(element) = at.checked_sub(1).and_then(|k| script.elements.get_mut(k)) {
            element.revision = Some(name.clone());
        }
    }
    script
}

// ---------------------------------------------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------------------------------------------

/// Whether some text, written as the first line of its own block, would be read as the kind of element it's from.
fn reads_as_action(text: &str) -> bool {
    let first = text.lines().next().unwrap_or("").trim();
    let t = first.trim_start();
    !(t.is_empty()
        || t.starts_with(['!', '#', '=', '>', '~', '@', '.', '['])
        || is_natural_heading(t)
        || is_transition_line(t)
        || is_capitals(t)
        || text.contains("/*")
        || text.contains("[["))
}

/// Writes a script as Fountain: the title page, then each element, with the marks that force an element (`!`, `.`,
/// `@`, `>`) only where it wouldn't be read as itself otherwise.
pub fn to_fountain(script: &Script) -> String {
    let mut out = String::new();
    if !script.title.is_empty() {
        for (key, value) in &script.title {
            if value.contains('\n') {
                out.push_str(&format!("{key}:\n"));
                for line in value.lines() {
                    out.push_str(&format!("   {line}\n"));
                }
            } else {
                out.push_str(&format!("{key}: {value}\n"));
            }
        }
        out.push('\n');
    }
    let mut previous: Option<&Element> = None;
    for e in &script.elements {
        // Dialogue's parts are together, with no blank line between.
        let together = previous.is_some_and(|p| matches!(p.kind, Kind::Character | Kind::Parenthetical | Kind::Dialogue | Kind::Lyrics) && matches!(e.kind, Kind::Parenthetical | Kind::Dialogue) || p.kind == Kind::Lyrics && e.kind == Kind::Lyrics);
        if previous.is_some() && !together {
            out.push('\n');
        }
        match e.kind {
            Kind::SceneHeading => {
                let natural = is_natural_heading(&e.text) && !e.text.starts_with('.');
                let mut line = if natural { e.text.clone() } else { format!(".{}", e.text) };
                if let Some(number) = &e.scene_number {
                    line.push_str(&format!(" #{number}#"));
                }
                out.push_str(&line);
            }
            Kind::Action => {
                if reads_as_action(&e.text) {
                    out.push_str(&e.text);
                } else {
                    out.push('!');
                    out.push_str(&e.text);
                }
            }
            Kind::Character => {
                let natural = is_capitals(&e.text) && !is_natural_heading(&e.text) && !e.text.starts_with(['!', '#', '=', '>', '~', '@', '.', '[']) && !is_transition_line(&e.text);
                out.push_str(&format!("{}{}{}", if natural { "" } else { "@" }, e.text, if e.dual { " ^" } else { "" }));
            }
            Kind::Parenthetical => out.push_str(&e.text),
            Kind::Dialogue => {
                // A blank line inside a speech is two spaces, so that the speech stays one.
                let lines: Vec<&str> = e.text.split('\n').map(|l| if l.is_empty() { "  " } else { l }).collect();
                out.push_str(&lines.join("\n"));
            }
            Kind::Transition => {
                if is_transition_line(&e.text) {
                    out.push_str(&e.text);
                } else {
                    out.push_str(&format!("> {}", e.text));
                }
            }
            Kind::Centered => out.push_str(&format!("> {} <", e.text)),
            Kind::Lyrics => {
                let lines: Vec<String> = e.text.split('\n').map(|l| format!("~{l}")).collect();
                out.push_str(&lines.join("\n"));
            }
            Kind::PageBreak => out.push_str("==="),
            Kind::Section(depth) => out.push_str(&format!("{} {}", "#".repeat(depth.max(1) as usize), e.text)),
            Kind::Synopsis => out.push_str(&format!("= {}", e.text)),
            Kind::Note => out.push_str(&format!("[[{}]]", e.text)),
        }
        if let Some(revision) = &e.revision
            && !matches!(e.kind, Kind::PageBreak | Kind::Note)
        {
            out.push_str(&format!(" [[rev: {revision}]]"));
        }
        out.push('\n');
        previous = Some(e);
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Emphasis
// ---------------------------------------------------------------------------------------------------------------

/// A piece of text with the same emphasis all through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// Reads the emphasis in a line: `***bold italic***`, `**bold**`, `*italic*` and `_underline_`, which can be one
/// inside another. A backslash makes the next mark an ordinary character (`\*`). A mark that is never closed is
/// only text.
pub fn emphasis(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut underline) = (false, false, false);
    let mut current = String::new();
    let flush = |spans: &mut Vec<Span>, current: &mut String, bold: bool, italic: bool, underline: bool| {
        if !current.is_empty() {
            spans.push(Span { text: std::mem::take(current), bold, italic, underline });
        }
    };
    // Whether a mark opened here is closed later on, and not escaped.
    let closes = |from: usize, mark: &[char]| -> bool {
        let mut k = from;
        while k + mark.len() <= chars.len() {
            if chars[k] == '\\' {
                k += 2;
                continue;
            }
            if chars[k..k + mark.len()] == *mark && (mark.len() > 1 || chars.get(k + 1) != Some(&mark[0])) {
                return true;
            }
            k += 1;
        }
        false
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && matches!(chars[i + 1], '*' | '_' | '\\' | '[' | ']' | '#' | '/' | '~' | '@' | '!' | '=' | '>' | '.') {
            current.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '*' {
            let run = chars[i..].iter().take_while(|&&x| x == '*').count().min(3);
            // The marks that close, or open if they would be closed.
            let mark: Vec<char> = vec!['*'; run];
            let opening = if run == 3 {
                !(bold && italic) && closes(i + 3, &mark)
            } else if run == 2 {
                !bold && closes(i + 2, &mark)
            } else {
                !italic && closes(i + 1, &mark)
            };
            let closing = match run {
                3 => bold && italic,
                2 => bold,
                _ => italic,
            };
            if closing || opening {
                flush(&mut spans, &mut current, bold, italic, underline);
                let on = !closing;
                match run {
                    3 => {
                        bold = on;
                        italic = on;
                    }
                    2 => bold = on,
                    _ => italic = on,
                }
                i += run;
                continue;
            }
            current.extend(std::iter::repeat_n('*', run));
            i += run;
            continue;
        }
        if c == '_' {
            let opening = !underline && closes(i + 1, &['_']);
            if underline || opening {
                flush(&mut spans, &mut current, bold, italic, underline);
                underline = !underline;
                i += 1;
                continue;
            }
        }
        current.push(c);
        i += 1;
    }
    flush(&mut spans, &mut current, bold, italic, underline);
    spans
}

/// The text with its emphasis marks and escapes taken off.
pub fn plain(text: &str) -> String {
    emphasis(text).into_iter().map(|s| s.text).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The scene navigator and the characters
// ---------------------------------------------------------------------------------------------------------------

/// What the navigator lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// An outline section, with its depth (1 for `#`).
    Section(u8),
    Scene,
    Synopsis,
}

/// A place in the navigator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub entry: Entry,
    pub line: usize,
    /// The heading, section name or summary, without emphasis marks.
    pub text: String,
    /// A scene's number: the one written, or its place among the scenes counting from 1.
    pub number: Option<String>,
}

/// The sections, scenes and synopses of a script in order, the scenes numbered.
pub fn navigator(script: &Script) -> Vec<Place> {
    let mut out = Vec::new();
    let mut scenes = 0;
    for e in &script.elements {
        let (entry, number) = match e.kind {
            Kind::Section(depth) => (Entry::Section(depth), None),
            Kind::Synopsis => (Entry::Synopsis, None),
            Kind::SceneHeading => {
                scenes += 1;
                (Entry::Scene, Some(e.scene_number.clone().unwrap_or_else(|| scenes.to_string())))
            }
            _ => continue,
        };
        out.push(Place { entry, line: e.line, text: plain(&e.text), number });
    }
    out
}

/// One speaker, as the characters' list shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    /// The name in capitals, without extensions such as `(V.O.)`.
    pub name: String,
    /// How many times they speak (dialogue blocks).
    pub lines: usize,
    /// The words they say, not counting parentheticals.
    pub words: usize,
    /// Where they speak: the scene's number and heading, and its line. Each scene once, in order.
    pub scenes: Vec<(Option<String>, String, usize)>,
}

/// A character's name as a list would have it: no extension, no `^`, in capitals.
pub fn speaker_name(cue: &str) -> String {
    let name = cue.trim().trim_start_matches('@').trim_end_matches('^').trim();
    let name = name.split('(').next().unwrap_or(name);
    plain(name).trim().to_uppercase()
}

/// Everyone who speaks, the one with most words first (then by name).
pub fn speakers(script: &Script) -> Vec<Speaker> {
    let mut found: Vec<Speaker> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut scene: Option<(Option<String>, String, usize)> = None;
    let mut scenes = 0;
    let mut current: Option<usize> = None;
    for e in &script.elements {
        match e.kind {
            Kind::SceneHeading => {
                scenes += 1;
                scene = Some((Some(e.scene_number.clone().unwrap_or_else(|| scenes.to_string())), plain(&e.text), e.line));
                current = None;
            }
            Kind::Character => {
                let name = speaker_name(&e.text);
                if name.is_empty() {
                    current = None;
                    continue;
                }
                let at = *index.entry(name.clone()).or_insert_with(|| {
                    found.push(Speaker { name, lines: 0, words: 0, scenes: Vec::new() });
                    found.len() - 1
                });
                found[at].lines += 1;
                if let Some(s) = &scene
                    && !found[at].scenes.iter().any(|(_, _, line)| *line == s.2)
                {
                    found[at].scenes.push(s.clone());
                }
                current = Some(at);
            }
            Kind::Dialogue => {
                if let Some(at) = current {
                    found[at].words += plain(&e.text).split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
                }
            }
            Kind::Parenthetical | Kind::Lyrics => {}
            _ => current = None,
        }
    }
    found.sort_by(|a, b| b.words.cmp(&a.words).then_with(|| a.name.cmp(&b.name)));
    found
}

// ---------------------------------------------------------------------------------------------------------------
// Typing
// ---------------------------------------------------------------------------------------------------------------

/// The lines of a script being typed, as the editor gives them.
pub struct Lines<'a> {
    pub len: usize,
    pub get: &'a dyn Fn(usize) -> Arc<str>,
}

impl Lines<'_> {
    fn blank(&self, i: usize) -> bool {
        i >= self.len || (self.get)(i).trim().is_empty()
    }
}

/// What a line is, as far as what Tab and Enter should do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Empty,
    Heading,
    Action,
    Character,
    Parenthetical,
    Dialogue,
    Transition,
    /// A section, note, centred text, lyrics or the like, which have no keys of their own.
    Other,
}

/// What the line is, from where it stands in its block of lines. (A line in capitals on its own counts as a
/// character, as it's what is being typed, though it's action until dialogue follows it.)
pub fn spot_of(lines: &Lines, line: usize) -> Spot {
    let text = (lines.get)(line);
    let t = text.trim();
    if t.is_empty() {
        return Spot::Empty;
    }
    let mut start = line;
    while start > 0 && !lines.blank(start - 1) {
        start -= 1;
    }
    if start < line {
        return match spot_of(lines, start) {
            Spot::Character if t.starts_with('~') => Spot::Other,
            Spot::Character if t.starts_with('(') => Spot::Parenthetical,
            Spot::Character => Spot::Dialogue,
            Spot::Other => Spot::Other,
            _ => Spot::Action,
        };
    }
    if t.starts_with(['#', '=', '~']) || t.starts_with("[[") || (t.starts_with('>') && t.ends_with('<') && t.len() > 1) {
        Spot::Other
    } else if t.starts_with('!') {
        Spot::Action
    } else if is_forced_heading(t) || is_natural_heading(t) {
        Spot::Heading
    } else if t.starts_with('>') || is_transition_line(t) {
        Spot::Transition
    } else if character_cue(t).is_some() {
        Spot::Character
    } else {
        Spot::Action
    }
}

/// A change the editor makes when Tab or Enter is pressed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// The caret's line is given this text.
    pub set_line: Option<String>,
    /// Lines to put in, from this line on (it can be the line count, to add at the end).
    pub insert_at: usize,
    pub rows: Vec<String>,
    /// Where the caret goes afterwards: its line counted after the lines are in, and its column.
    pub caret: (usize, usize),
    /// The caret's line is where a character's name (or a transition) is being typed, so letters come out in
    /// capitals until Enter.
    pub cue: bool,
}

/// What Enter does at the end of a line, or None if it should do what it always does. `cue` is whether the line is
/// one where a name is being typed.
pub fn on_enter(lines: &Lines, line: usize, cue: bool) -> Option<Edit> {
    let spot = spot_of(lines, line);
    match spot {
        Spot::Empty => {
            // An empty line standing apart from the block above is a place for a character's name.
            (!cue && (line == 0 || lines.blank(line - 1))).then(|| Edit { insert_at: line + 1, caret: (line, 0), cue: true, ..Edit::default() })
        }
        Spot::Heading | Spot::Action | Spot::Dialogue | Spot::Transition => {
            // A new element of action, after a blank line. Only at the end of a block, so nothing is joined on.
            let next = line + 1;
            if next >= lines.len {
                Some(Edit { insert_at: next, rows: vec![String::new(), String::new()], caret: (line + 2, 0), ..Edit::default() })
            } else if lines.blank(next) {
                let two = next + 1 < lines.len && !lines.blank(next + 1);
                let rows = if two { vec![String::new(), String::new()] } else { vec![String::new()] };
                Some(Edit { insert_at: next + 1, rows, caret: (next + 1, 0), ..Edit::default() })
            } else {
                None
            }
        }
        // After a name comes what they say, and after a parenthetical more of it: a new line, as usual.
        Spot::Character | Spot::Parenthetical | Spot::Other => None,
    }
}

/// What Tab does, or None if it should do what it always does. `at_end` is whether the caret is at the end of the line.
pub fn on_tab(lines: &Lines, line: usize, cue: bool, at_end: bool) -> Option<Edit> {
    let text = (lines.get)(line);
    let t = text.trim();
    match spot_of(lines, line) {
        Spot::Empty => {
            if line > 0 && !lines.blank(line - 1) {
                // Straight under a block: in a speech it's a parenthetical, otherwise it needs a line apart.
                if matches!(spot_of(lines, line - 1), Spot::Character | Spot::Parenthetical | Spot::Dialogue) {
                    return Some(Edit { set_line: Some("()".into()), insert_at: line + 1, caret: (line, 1), ..Edit::default() });
                }
                return Some(Edit { insert_at: line, rows: vec![String::new()], caret: (line + 1, 0), cue: true, ..Edit::default() });
            }
            Some(Edit { set_line: cue.then(|| "> ".to_string()), insert_at: line + 1, caret: (line, if cue { 2 } else { 0 }), cue: true, ..Edit::default() })
        }
        // An empty transition goes back to being a name.
        Spot::Transition if cue && t == ">" => Some(Edit { set_line: Some(String::new()), insert_at: line + 1, caret: (line, 0), cue: true, ..Edit::default() }),
        // An empty parenthetical becomes a transition, on a line of its own after the speech.
        Spot::Parenthetical if t.chars().all(|c| matches!(c, '(' | ')' | ' ')) && (line + 1 >= lines.len || lines.blank(line + 1)) => {
            Some(Edit { set_line: Some(String::new()), insert_at: line + 1, rows: vec!["> ".into()], caret: (line + 1, 2), cue: true })
        }
        // Dialogue goes on to a parenthetical below it.
        Spot::Dialogue if at_end && (line + 1 >= lines.len || lines.blank(line + 1)) => Some(Edit { insert_at: line + 1, rows: vec!["()".into()], caret: (line + 1, 1), ..Edit::default() }),
        _ => None,
    }
}

/// The line as it should be once a letter has been typed at its end, if that is in capitals and it isn't: a scene
/// heading, or a name being typed (`cue`).
pub fn capitalised(lines: &Lines, line: usize, cue: bool) -> Option<String> {
    let text = (lines.get)(line);
    let upper = text.to_uppercase();
    if *text == *upper {
        return None;
    }
    let wanted = cue || {
        // Only look further back for a line that could be a heading.
        let t = text.trim_start();
        (is_forced_heading(t) || is_natural_heading(t)) && spot_of(lines, line) == Spot::Heading
    };
    wanted.then_some(upper)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(script: &Script) -> Vec<Kind> {
        script.elements.iter().map(|e| e.kind).collect()
    }

    fn texts(script: &Script) -> Vec<&str> {
        script.elements.iter().map(|e| e.text.as_str()).collect()
    }

    // Tests of the syntax, from fountain.io/syntax's own examples.

    #[test]
    fn a_title_page_has_keys_with_values_across_lines() {
        let script = parse("Title:\n    _**BRICK & STEEL**_\n    _**FULL RETIRED**_\nCredit: Written by\nAuthor: Stu Maschwitz\nSource: Story by KTM\nDraft date: 1/20/2012\nContact:\n    Next Level Productions\n    1588 Mission Dr.\n\n====\n\nINT. GARAGE - DAY\n");
        assert_eq!(script.title[0], ("Title".to_string(), "_**BRICK & STEEL**_\n_**FULL RETIRED**_".to_string()));
        assert_eq!(script.title[1], ("Credit".to_string(), "Written by".to_string()));
        assert_eq!(script.title[3].0, "Source");
        assert_eq!(script.title[4], ("Draft date".to_string(), "1/20/2012".to_string()));
        assert_eq!(script.title[5].1, "Next Level Productions\n1588 Mission Dr.");
        assert_eq!(kinds(&script), [Kind::PageBreak, Kind::SceneHeading]);
    }

    #[test]
    fn fade_in_at_the_top_is_not_a_title_page() {
        let script = parse("FADE IN:\n\nINT. HOUSE - DAY\n");
        assert!(script.title.is_empty());
        assert_eq!(texts(&script), ["FADE IN:", "INT. HOUSE - DAY"]);
    }

    #[test]
    fn scene_headings_natural_forced_and_numbered() {
        let script = parse("INT. HOUSE - DAY\n\next. brick's pool - night\n\nINT./EXT. CAR - DAY #12A#\n\nI/E TRUCK\n\n.SNIPER SCOPE POV\n\n..not a heading\n\nINTERNAL MONOLOGUE\n\nEST. HILLS\n");
        let k = kinds(&script);
        assert_eq!(k[..5], [Kind::SceneHeading; 5]);
        assert_eq!(texts(&script)[..5], ["INT. HOUSE - DAY", "ext. brick's pool - night", "INT./EXT. CAR - DAY", "I/E TRUCK", "SNIPER SCOPE POV"]);
        assert_eq!(script.elements[2].scene_number.as_deref(), Some("12A"));
        assert_eq!(script.elements[1].scene_number, None);
        // `..` is only text: action.
        assert_eq!(script.elements[5].kind, Kind::Action);
        assert_eq!(script.elements[5].text, "..not a heading");
        // INTERNAL isn't INT.
        assert_eq!(script.elements[6].kind, Kind::Action);
        assert_eq!(script.elements[7].kind, Kind::SceneHeading);
    }

    #[test]
    fn a_heading_straight_above_action_is_still_a_heading() {
        let script = parse("INT. HOUSE - DAY\nMary comes in.\n");
        assert_eq!(kinds(&script), [Kind::SceneHeading, Kind::Action]);
    }

    #[test]
    fn action_keeps_its_line_breaks_and_indents_and_can_be_forced() {
        let script = parse("They drink.\n\tAnd drink more.\n    Still more.\n\n!SCARY SOUNDS\n\n!.not a heading\n");
        assert_eq!(script.elements[0].text, "They drink.\n    And drink more.\n    Still more.");
        assert_eq!((script.elements[1].kind, script.elements[1].text.as_str()), (Kind::Action, "SCARY SOUNDS"));
        assert_eq!(script.elements[2].text, ".not a heading");
    }

    #[test]
    fn characters_with_extensions_parentheticals_dialogue_and_forced_names() {
        let script = parse("STEEL (O.S.)\n(starting)\nHe's not all there.\nHe isn't.\n\n@McCLANE\nYippee.\n\nBRICK (cont'd)\nMore.\n");
        assert_eq!(kinds(&script), [Kind::Character, Kind::Parenthetical, Kind::Dialogue, Kind::Character, Kind::Dialogue, Kind::Character, Kind::Dialogue]);
        assert_eq!(script.elements[0].text, "STEEL (O.S.)");
        assert_eq!(script.elements[2].text, "He's not all there.\nHe isn't.");
        assert_eq!(script.elements[3].text, "McCLANE");
        assert_eq!(script.elements[5].text, "BRICK (cont'd)");
    }

    #[test]
    fn a_capitals_line_with_no_dialogue_after_it_is_action() {
        let script = parse("Mary smiles.\n\nTHE END\n\nBANG!\nShe falls.\n\nNUMBER 23\n");
        assert_eq!(script.elements[1].kind, Kind::Action, "THE END is followed by a blank line");
        assert_eq!(script.elements[2].kind, Kind::Character, "BANG! has a line after it, so it's a name");
        assert_eq!(script.elements[4].kind, Kind::Action, "the end of the text is no dialogue");
        let nothing = parse("23\n9 8\n");
        assert_eq!(kinds(&nothing), [Kind::Action], "a name needs a letter");
    }

    #[test]
    fn dual_dialogue_marks_the_second_speaker() {
        let script = parse("BRICK\nScrew retirement.\n\nSTEEL ^\nScrew retirement!\n(shouting)\nNow!\n");
        assert_eq!(kinds(&script), [Kind::Character, Kind::Dialogue, Kind::Character, Kind::Dialogue, Kind::Parenthetical, Kind::Dialogue]);
        assert!(!script.elements[0].dual && !script.elements[1].dual);
        assert!(script.elements[2..].iter().all(|e| e.dual));
        assert_eq!(script.elements[2].text, "STEEL");
    }

    #[test]
    fn two_spaces_keep_a_speech_going_across_a_blank_line() {
        let script = parse("DAN\nFirst.\n  \nSecond.\n\nAction.\n");
        assert_eq!(kinds(&script), [Kind::Character, Kind::Dialogue, Kind::Action]);
        assert_eq!(script.elements[1].text, "First.\n\nSecond.");
    }

    #[test]
    fn transitions_natural_and_forced_and_centred_text() {
        let script = parse("CUT TO:\n\n> Burn to white.\n\n> THE END <\n\nFADE IN:\n\nCUT TO:\nMary\n");
        assert_eq!(kinds(&script)[..3], [Kind::Transition, Kind::Transition, Kind::Centered]);
        assert_eq!(texts(&script)[..3], ["CUT TO:", "Burn to white.", "THE END"]);
        assert_eq!(script.elements[3].kind, Kind::Action, "FADE IN: doesn't end in TO:");
        // A TO: line with something under it isn't a transition (it's a name).
        assert_eq!(script.elements[4].kind, Kind::Character);
    }

    #[test]
    fn page_breaks_lyrics_sections_and_synopses() {
        let script = parse("===\n\n~Willy Wonka!\n~The chocolatier!\n\n# Act I\n\n## Sequence 2\n\n= Set up the story.\n\n==\n");
        assert_eq!(kinds(&script), [Kind::PageBreak, Kind::Lyrics, Kind::Lyrics, Kind::Section(1), Kind::Section(2), Kind::Synopsis, Kind::Synopsis]);
        assert_eq!(texts(&script)[1..6], ["Willy Wonka!", "The chocolatier!", "Act I", "Sequence 2", "Set up the story."]);
    }

    #[test]
    fn lyrics_inside_dialogue_stay_with_the_speaker() {
        let script = parse("WILLY\n~La la la\nAnd then talks.\n");
        assert_eq!(kinds(&script), [Kind::Character, Kind::Lyrics, Kind::Dialogue]);
    }

    #[test]
    fn notes_inline_across_lines_and_alone() {
        let script = parse("She turns [[or does she?]] away.\n\n[[A note of its own]]\n\nMore action [[this note\ngoes over two lines]] ends.\n\n[[never closed\n\nAfter.\n");
        assert_eq!(script.elements[0].text, "She turns away.");
        assert_eq!((script.elements[1].kind, script.elements[1].text.as_str()), (Kind::Note, "A note of its own"));
        assert_eq!(script.elements[2].text, "More action ends.");
        // A note can't hold a blank line, so this one is only text.
        assert_eq!(script.elements[3].text, "[[never closed");
        assert_eq!(script.elements[4].text, "After.");
    }

    #[test]
    fn a_note_between_lines_of_a_block_doesnt_split_it() {
        let script = parse("Line one.\n[[remember this]]\nLine two.\n");
        assert_eq!(kinds(&script), [Kind::Action]);
        assert_eq!(script.elements[0].text, "Line one.\nLine two.");
    }

    #[test]
    fn the_boneyard_is_taken_out_across_blocks() {
        let script = parse("Before /* gone */ after.\n\n/* a whole block\n\nand another\n\nand a third */\n\nINT. HOUSE - DAY\n\nStays /* until\nhere */ the end.\n\n/* never closed\n\nGone.\n");
        assert_eq!(texts(&script), ["Before  after.", "INT. HOUSE - DAY", "Stays\n the end."]);
        assert_eq!(script.elements.len(), 3);
        assert_eq!(script.elements[1].line, 8, "line numbers are of the text as written");
        // A boneyard in the middle of action doesn't split it.
        let joined = parse("One.\n/* hidden\nlines */\nTwo.\n");
        assert_eq!(joined.elements[0].text, "One.\nTwo.");
    }

    #[test]
    fn elements_know_the_line_they_are_on() {
        let script = parse("Title: X\n\nINT. A - DAY\n\nHi.\n\nMARY\nHello.\n");
        let lines: Vec<usize> = script.elements.iter().map(|e| e.line).collect();
        assert_eq!(lines, [2, 4, 6, 7]);
    }

    #[test]
    fn emphasis_is_read_in_all_its_forms_and_escapes() {
        let s = |text: &str| emphasis(text).into_iter().map(|s| (s.text, s.bold, s.italic, s.underline)).collect::<Vec<_>>();
        assert_eq!(s("a *b* c"), [("a ".into(), false, false, false), ("b".into(), false, true, false), (" c".into(), false, false, false)]);
        assert_eq!(s("**b**"), [("b".into(), true, false, false)]);
        assert_eq!(s("***b***"), [("b".into(), true, true, false)]);
        assert_eq!(s("_u_"), [("u".into(), false, false, true)]);
        assert_eq!(s("_**both**_"), [("both".into(), true, false, true)]);
        assert_eq!(s(r"not \*italic\*"), [("not *italic*".into(), false, false, false)]);
        assert_eq!(s("2 * 3 = 6"), [("2 * 3 = 6".into(), false, false, false)], "a mark never closed is text");
        assert_eq!(plain("*a* **b** _c_ \\_d"), "a b c _d");
    }

    #[test]
    fn a_whole_script_is_written_back_as_the_same_script() {
        let text = "Title: Big Fish\nAuthor: John August\nContact:\n   Me\n   Here\n\n# Act I\n\n= They meet.\n\nINT. KITCHEN - DAY #1#\n\nMary pours tea.\n  It's cold.\n\n!BANG\n\nMARY (V.O.)\n(quietly)\nIt always is.\n  \nReally.\n\n@McCoy ^\nYes.\n\nCUT TO:\n\n> Smash out.\n\n> THE END <\n\n~Sing\n\n===\n\n.flashback\n\n[[a note]]\n\nINT. END - NIGHT\n";
        let script = parse(text);
        let written = to_fountain(&script);
        let again = parse(&written);
        let strip = |s: &Script| s.elements.iter().map(|e| (e.kind, e.text.clone(), e.dual, e.scene_number.clone())).collect::<Vec<_>>();
        assert_eq!(strip(&again), strip(&script), "\n{written}");
        assert_eq!(again.title, script.title);
        assert!(written.contains("!BANG") && written.contains("@McCoy ^") && written.contains("> Smash out.") && written.contains(".flashback"), "{written}");
        assert!(written.contains("INT. KITCHEN - DAY #1#"));
    }

    #[test]
    fn a_script_made_of_elements_is_written_with_the_marks_it_needs() {
        let mut script = Script::default();
        script.elements.push(Element::new(Kind::Action, "ANGRY SHOUTING", 0));
        script.elements.push(Element::new(Kind::Character, "dr who", 0));
        script.elements.push(Element::new(Kind::Dialogue, "Hello.", 0));
        script.elements.push(Element::new(Kind::Transition, "Fade out.", 0));
        let written = to_fountain(&script);
        assert_eq!(written, "!ANGRY SHOUTING\n\n@dr who\nHello.\n\n> Fade out.\n");
    }

    // The navigator and the characters.

    fn short() -> Script {
        parse("# ACT ONE\n\n= The start.\n\nINT. KITCHEN - DAY\n\nMARY\nHello there, *Tom*.\n\nTOM (V.O.)\n(quietly)\nHi.\n\nEXT. GARDEN - DAY #7#\n\nMARY\nOh.\n\nMARY\nWell then.\n\n@Tom\nYes yes yes.\n\nINT. SHED - NIGHT\n")
    }

    #[test]
    fn the_navigator_lists_sections_synopses_and_numbered_scenes() {
        let places = navigator(&short());
        let shown: Vec<(Entry, Option<&str>, &str)> = places.iter().map(|p| (p.entry, p.number.as_deref(), p.text.as_str())).collect();
        assert_eq!(shown, [(Entry::Section(1), None, "ACT ONE"), (Entry::Synopsis, None, "The start."), (Entry::Scene, Some("1"), "INT. KITCHEN - DAY"), (Entry::Scene, Some("7"), "EXT. GARDEN - DAY"), (Entry::Scene, Some("3"), "INT. SHED - NIGHT")]);
        assert_eq!(places.iter().map(|p| p.line).collect::<Vec<_>>(), [0, 2, 4, 13, 24]);
    }

    #[test]
    fn the_characters_are_counted_with_their_scenes_and_sorted_by_words() {
        let all = speakers(&short());
        let shown: Vec<(&str, usize, usize)> = all.iter().map(|s| (s.name.as_str(), s.lines, s.words)).collect();
        // MARY: "Hello there, Tom." 3 + "Oh." 1 + "Well then." 2 = 6; TOM: "Hi." 1 + "Yes yes yes." 3 = 4.
        assert_eq!(shown, [("MARY", 3, 6), ("TOM", 2, 4)]);
        let tom_scenes: Vec<&str> = all[1].scenes.iter().map(|(_, heading, _)| heading.as_str()).collect();
        assert_eq!(tom_scenes, ["INT. KITCHEN - DAY", "EXT. GARDEN - DAY"]);
        assert_eq!(all[0].scenes.len(), 2, "each scene once");
        assert_eq!(all[0].scenes[1].0.as_deref(), Some("7"));
    }

    // Typing.

    fn with_lines<R>(rows: &[&str], then: impl FnOnce(&Lines) -> R) -> R {
        let owned: Vec<Arc<str>> = rows.iter().map(|r| Arc::from(*r)).collect();
        let get = |i: usize| owned.get(i).cloned().unwrap_or_else(|| Arc::from(""));
        then(&Lines { len: owned.len(), get: &get })
    }

    #[test]
    fn lines_are_told_apart_by_where_they_stand() {
        let rows = ["INT. A - DAY", "", "He runs.", "", "MARY", "(softly)", "Hello.", "", "CUT TO:", "", "", "> THE END <"];
        with_lines(&rows, |l| {
            let got: Vec<Spot> = (0..rows.len()).map(|i| spot_of(l, i)).collect();
            assert_eq!(got, [Spot::Heading, Spot::Empty, Spot::Action, Spot::Empty, Spot::Character, Spot::Parenthetical, Spot::Dialogue, Spot::Empty, Spot::Transition, Spot::Empty, Spot::Empty, Spot::Other]);
        });
    }

    #[test]
    fn enter_follows_the_elements() {
        // After a heading, at the end of the script: a blank line and action.
        with_lines(&["INT. A - DAY"], |l| {
            let e = on_enter(l, 0, false).unwrap();
            assert_eq!((e.insert_at, e.rows.clone(), e.caret), (1, vec![String::new(), String::new()], (2, 0)));
        });
        // After a name: an ordinary new line, for the dialogue. After dialogue: action; and then a name.
        with_lines(&["", "MARY"], |l| assert!(on_enter(l, 1, false).is_none()));
        with_lines(&["MARY", "Hello."], |l| {
            let e = on_enter(l, 1, false).unwrap();
            assert_eq!(e.rows.len(), 2);
            assert_eq!(e.caret, (3, 0));
        });
        with_lines(&["MARY", "Hello.", "", ""], |l| {
            let e = on_enter(l, 3, false).unwrap();
            assert!(e.cue && e.rows.is_empty() && e.caret == (3, 0), "the second Enter makes room for a name: {e:?}");
            assert!(on_enter(l, 3, true).is_none(), "and a third is an ordinary new line");
        });
        // With a blank line already below, one new line goes after it; with more text, a blank to keep it apart.
        with_lines(&["Hi.", "", "More."], |l| {
            let e = on_enter(l, 0, false).unwrap();
            assert_eq!((e.insert_at, e.rows.len(), e.caret), (2, 2, (2, 0)));
        });
        // Inside a block of action lines, Enter is ordinary.
        with_lines(&["One.", "Two."], |l| assert!(on_enter(l, 0, false).is_none()));
        // After a parenthetical, dialogue goes on.
        with_lines(&["MARY", "(softly)"], |l| assert!(on_enter(l, 1, false).is_none()));
    }

    #[test]
    fn tab_makes_names_parentheticals_and_transitions() {
        // On an empty line apart from the rest: a name.
        with_lines(&["Hi.", ""], |l| {
            let e = on_tab(l, 1, false, true).unwrap();
            assert!(e.cue && e.set_line.is_none());
        });
        // Tab again: a transition; again: a name.
        with_lines(&["Hi.", "", ""], |l| {
            let e = on_tab(l, 2, true, true).unwrap();
            assert_eq!((e.set_line.as_deref(), e.caret), (Some("> "), (2, 2)));
        });
        with_lines(&["Hi.", "", "> "], |l| {
            let e = on_tab(l, 2, true, true).unwrap();
            assert_eq!(e.set_line.as_deref(), Some(""));
        });
        // Under a name or in dialogue: a parenthetical, then a transition.
        with_lines(&["MARY", ""], |l| {
            let e = on_tab(l, 1, false, true).unwrap();
            assert_eq!((e.set_line.as_deref(), e.caret), (Some("()"), (1, 1)));
        });
        with_lines(&["MARY", "Hello."], |l| {
            let e = on_tab(l, 1, false, true).unwrap();
            assert_eq!((e.rows.clone(), e.caret), (vec!["()".to_string()], (2, 1)));
        });
        with_lines(&["MARY", "Hello.", "()"], |l| {
            let e = on_tab(l, 2, false, false).unwrap();
            assert_eq!((e.set_line.as_deref(), e.rows.clone(), e.caret, e.cue), (Some(""), vec!["> ".to_string()], (3, 2), true));
        });
        // Straight under action, an empty line first gets a blank line above it.
        with_lines(&["He runs.", ""], |l| {
            let e = on_tab(l, 1, false, true).unwrap();
            assert_eq!((e.insert_at, e.rows.clone(), e.caret), (1, vec![String::new()], (2, 0)));
        });
        // Elsewhere Tab is a tab.
        with_lines(&["He runs."], |l| assert!(on_tab(l, 0, false, true).is_none()));
    }

    #[test]
    fn headings_and_names_are_typed_in_capitals() {
        with_lines(&["", "int. kitchen - day"], |l| assert_eq!(capitalised(l, 1, false).as_deref(), Some("INT. KITCHEN - DAY")));
        with_lines(&["", ".back home"], |l| assert_eq!(capitalised(l, 1, false).as_deref(), Some(".BACK HOME")));
        with_lines(&["", "mary (cont'd)"], |l| assert_eq!(capitalised(l, 1, true).as_deref(), Some("MARY (CONT'D)")));
        with_lines(&["", "mary walks in"], |l| assert_eq!(capitalised(l, 1, false), None, "ordinary action is left alone"));
        with_lines(&["He said", "int. so"], |l| assert_eq!(capitalised(l, 1, false), None, "in the middle of a block it isn't a heading"));
        with_lines(&["", "INT. A"], |l| assert_eq!(capitalised(l, 1, false), None));
    }
}

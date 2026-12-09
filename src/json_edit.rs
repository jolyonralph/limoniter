//! What can be done to JSON text from its tree, as small changes to the text: set a value, rename a key, delete,
//! add, duplicate, move. Each works out the bytes to change (never more than it has to), so comments, layout and key
//! order elsewhere stay as they were. Also the paths shown for a node, and the search over a tree. No window code.

use crate::i18n::tr;
use crate::json_spans::{self as spans, NONE, Node, Ty};

/// One change of the text: bytes start..end become `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

fn edit(start: usize, end: usize, text: impl Into<String>) -> Edit {
    Edit { start, end, text: text.into() }
}

/// A step on the way to a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

/// A text and the tree read from it.
#[derive(Clone, Copy)]
pub struct Tree<'a> {
    pub text: &'a str,
    pub nodes: &'a [Node],
}

pub type Change = (Vec<Edit>, Option<Vec<Seg>>);

impl<'a> Tree<'a> {
    pub fn slice(&self, span: (u32, u32)) -> &'a str {
        &self.text[span.0 as usize..span.1 as usize]
    }

    pub fn key_text(&self, i: usize) -> String {
        let n = &self.nodes[i];
        if n.has_key() { spans::unescape(self.slice(n.key)) } else { String::new() }
    }

    pub fn value_text(&self, i: usize) -> &'a str {
        self.slice(self.nodes[i].value)
    }

    pub fn children(&self, i: usize) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.nodes[i].children as usize);
        let mut c = i + 1;
        while c < self.nodes[i].end as usize {
            out.push(c);
            c = self.nodes[c].end as usize;
        }
        out
    }

    pub fn path_of(&self, mut i: usize) -> Vec<Seg> {
        let mut out = Vec::new();
        while self.nodes[i].parent != NONE {
            let n = &self.nodes[i];
            out.push(if n.has_key() { Seg::Key(self.key_text(i)) } else { Seg::Index(n.index as usize) });
            i = n.parent as usize;
        }
        out.reverse();
        out
    }

    pub fn find(&self, path: &[Seg]) -> Option<usize> {
        let mut at = 0;
        if self.nodes.is_empty() {
            return None;
        }
        for seg in path {
            at = match seg {
                Seg::Index(n) => {
                    let n = *n;
                    if n >= self.nodes[at].children as usize {
                        return None;
                    }
                    // Walks from the first child, hopping over each child's own descendants.
                    let mut c = at + 1;
                    for _ in 0..n {
                        c = self.nodes[c].end as usize;
                    }
                    c
                }
                Seg::Key(k) => self.children(at).into_iter().rev().find(|c| self.nodes[*c].has_key() && self.key_text(*c) == *k)?,
            };
        }
        Some(at)
    }

    /// The deepest value whose member covers this byte.
    pub fn at_offset(&self, off: usize) -> Option<usize> {
        let mut i = self.nodes.partition_point(|n| n.start() <= off).checked_sub(1)?;
        loop {
            let n = &self.nodes[i];
            // A caret just after a scalar is still on it.
            if off < n.stop() || (!n.is_container() && off == n.stop()) || n.parent == NONE {
                return Some(i);
            }
            i = n.parent as usize;
        }
    }

    fn line_start(&self, off: usize) -> usize {
        self.text[..off].rfind('\n').map_or(0, |p| p + 1)
    }

    /// The spaces and tabs a line starts with.
    pub fn indent_at(&self, off: usize) -> &'a str {
        let from = self.line_start(off);
        let rest = &self.text[from..];
        &rest[..rest.len() - rest.trim_start_matches([' ', '\t']).len()]
    }

    /// Whether only spaces and tabs come before this byte on its line.
    pub fn first_on_line(&self, off: usize) -> bool {
        self.text[self.line_start(off)..off].chars().all(|c| c == ' ' || c == '\t')
    }

    /// The end of the line from here, if all that is left of it is spaces and a comment.
    fn quiet_rest_of_line(&self, from: usize) -> Option<usize> {
        let mut at = from;
        loop {
            let rest = &self.text[at..];
            let trimmed = rest.trim_start_matches([' ', '\t']);
            at += rest.len() - trimmed.len();
            if trimmed.is_empty() || trimmed.starts_with('\n') {
                return Some(at);
            }
            if trimmed.starts_with("//") {
                return Some(at + trimmed.find('\n').unwrap_or(trimmed.len()));
            }
            if let Some(body) = trimmed.strip_prefix("/*") {
                let close = body.find("*/")?;
                if body[..close].contains('\n') {
                    return None;
                }
                at += 2 + close + 2;
                continue;
            }
            return None;
        }
    }

    /// One level of indentation as the file uses it.
    pub fn indent_unit(&self) -> String {
        for (i, n) in self.nodes.iter().enumerate().skip(1) {
            if n.depth == 1 && self.first_on_line(n.start()) {
                let own = self.indent_at(n.start());
                let parent = self.indent_at(self.nodes[n.parent as usize].start());
                let _ = i;
                if let Some(extra) = own.strip_prefix(parent).filter(|e| !e.is_empty()) {
                    return extra.to_string();
                }
            }
        }
        "  ".to_string()
    }

    /// A key not yet used among this object's members.
    pub fn fresh_key(&self, object: usize) -> String {
        let used: Vec<String> = self.children(object).into_iter().map(|c| self.key_text(c)).collect();
        let base = "new_key";
        let mut name = base.to_string();
        let mut n = 2;
        while used.contains(&name) {
            name = format!("{base}{n}");
            n += 1;
        }
        name
    }

    // ---------- Changes ----------

    /// Puts a new value (as JSON text) where this one is.
    pub fn set_value(&self, i: usize, literal: &str) -> Vec<Edit> {
        let n = &self.nodes[i];
        vec![edit(n.value.0 as usize, n.value.1 as usize, literal)]
    }

    pub fn rename_key(&self, i: usize, key: &str) -> Result<Vec<Edit>, String> {
        let n = &self.nodes[i];
        if !n.has_key() {
            return Err(tr("Only a member of an object has a key.").to_string());
        }
        Ok(vec![edit(n.key.0 as usize, n.key.1 as usize, spans::escape(key))])
    }

    pub fn delete(&self, i: usize) -> Result<Change, String> {
        let n = &self.nodes[i];
        if n.parent == NONE {
            return Err(tr("The whole document can't be deleted from the tree.").to_string());
        }
        let p = n.parent as usize;
        let sibs = self.children(p);
        let pos = n.index as usize;
        let (start, stop) = (n.start(), n.stop());
        let after = n.comma_at().map_or(stop, |c| c + 1);
        let mut edits = Vec::new();
        let alone = if self.first_on_line(start) { self.quiet_rest_of_line(after) } else { None };
        let sel_path = {
            let mut path = self.path_of(p);
            // What is selected afterwards: the next one, which takes this one's place, or else the one before.
            if pos + 1 < sibs.len() {
                path.push(if self.nodes[p].ty == Ty::Array { Seg::Index(pos) } else { Seg::Key(self.key_text(sibs[pos + 1])) });
            } else if pos > 0 {
                path.push(if self.nodes[p].ty == Ty::Array { Seg::Index(pos - 1) } else { Seg::Key(self.key_text(sibs[pos - 1])) });
            }
            path
        };
        let last_without_comma = pos + 1 == sibs.len() && n.comma_at().is_none();
        if let Some(end_of_line) = alone {
            // Whole lines go, the line ending with them.
            let to = if end_of_line < self.text.len() { end_of_line + 1 } else { end_of_line };
            edits.push(edit(self.line_start(start), to, ""));
            // The one before loses its comma if this was the last and had none, so strict JSON stays strict.
            if last_without_comma && pos > 0 && let Some(c) = self.nodes[sibs[pos - 1]].comma_at() {
                edits.push(edit(c, c + 1, ""));
            }
        } else if pos + 1 < sibs.len() {
            edits.push(edit(start, self.nodes[sibs[pos + 1]].start(), ""));
        } else if pos > 0 {
            // Last: from the comma before it to its own end (keeping a trailing comma if it had one).
            let prev = &self.nodes[sibs[pos - 1]];
            edits.push(edit(prev.stop(), n.stop(), ""));
        } else {
            edits.push(edit(start, after, ""));
        }
        Ok((edits, Some(sel_path)))
    }

    /// Adds a member after this one (a key and a value for an object, an element for an array), as text.
    pub fn insert_after(&self, i: usize, member: &str) -> Vec<Edit> {
        let n = &self.nodes[i];
        let after = n.comma_at().map_or(n.stop(), |c| c + 1);
        if self.first_on_line(n.start()) && let Some(eol) = self.quiet_rest_of_line(after) {
            let indent = self.indent_at(n.start());
            let mut edits = Vec::new();
            if n.comma.eq(&NONE) {
                edits.push(edit(n.stop(), n.stop(), ","));
                edits.push(edit(eol, eol, format!("\n{indent}{member}")));
            } else {
                edits.push(edit(eol, eol, format!("\n{indent}{member},")));
            }
            return edits;
        }
        if n.comma.eq(&NONE) { vec![edit(n.stop(), n.stop(), format!(", {member}"))] } else { vec![edit(after, after, format!(" {member},"))] }
    }

    fn new_member(&self, parent: usize) -> (String, Seg) {
        if self.nodes[parent].ty == Ty::Object {
            let key = self.fresh_key(parent);
            (format!("{}: null", spans::escape(&key)), Seg::Key(key))
        } else {
            ("null".to_string(), Seg::Index(self.nodes[parent].children as usize))
        }
    }

    /// Adds a new member (set to null) after this one.
    pub fn add_after(&self, i: usize) -> Result<Change, String> {
        let p = self.nodes[i].parent;
        if p == NONE {
            return Err(tr("There is nothing beside the whole document; add inside it instead.").to_string());
        }
        let p = p as usize;
        let (member, seg) = self.new_member(p);
        let seg = match seg {
            Seg::Index(_) => Seg::Index(self.nodes[i].index as usize + 1),
            key => key,
        };
        let mut path = self.path_of(p);
        path.push(seg);
        Ok((self.insert_after(i, &member), Some(path)))
    }

    /// Adds a new member at the end of this object or array.
    pub fn add_child(&self, i: usize) -> Result<Change, String> {
        let n = &self.nodes[i];
        if !n.is_container() {
            return Err(tr("Only an object or an array can hold members.").to_string());
        }
        let (member, seg) = self.new_member(i);
        let mut path = self.path_of(i);
        path.push(seg);
        Ok((self.add_member_text(i, &member)?, Some(path)))
    }

    /// Adds this text (a `"key": value` for an object, a value for an array) at the end of the object or array,
    /// laid out like the members already there.
    pub fn add_member_text(&self, i: usize, member: &str) -> Result<Vec<Edit>, String> {
        let n = &self.nodes[i];
        if !n.is_container() {
            return Err(tr("Only an object or an array can hold members.").to_string());
        }
        if n.children > 0 {
            let last = *self.children(i).last().expect("has children");
            return Ok(self.insert_after(last, member));
        }
        let (open, close) = (n.value.0 as usize + 1, n.value.1 as usize - 1);
        let inside = &self.text[open..close];
        let root = &self.nodes[0];
        let compact = !self.text[root.value.0 as usize..root.value.1 as usize].contains('\n');
        Ok(if compact {
            vec![edit(open, close, member)]
        } else {
            let indent = self.indent_at(n.start());
            let unit = self.indent_unit();
            if inside.trim().is_empty() {
                vec![edit(open, close, format!("\n{indent}{unit}{member}\n{indent}"))]
            } else {
                vec![edit(open, open, format!("\n{indent}{unit}{member}"))]
            }
        })
    }

    /// A copy of this member right after it (an object's copy has its key given "_copy").
    pub fn duplicate(&self, i: usize) -> Result<Change, String> {
        let n = &self.nodes[i];
        if n.parent == NONE {
            return Err(tr("The whole document can't be duplicated.").to_string());
        }
        let p = n.parent as usize;
        let mut path = self.path_of(p);
        let member = if n.has_key() {
            let mut key = format!("{}_copy", self.key_text(i));
            let used: Vec<String> = self.children(p).into_iter().map(|c| self.key_text(c)).collect();
            let base = key.clone();
            let mut k = 2;
            while used.contains(&key) {
                key = format!("{base}{k}");
                k += 1;
            }
            path.push(Seg::Key(key.clone()));
            format!("{}{}", spans::escape(&key), &self.text[n.key.1 as usize..n.stop()])
        } else {
            path.push(Seg::Index(n.index as usize + 1));
            self.text[n.start()..n.stop()].to_string()
        };
        Ok((self.insert_after(i, &member), Some(path)))
    }

    /// Swaps this member with the one before it (`-1`) or after it (`1`).
    pub fn move_by(&self, i: usize, delta: i32) -> Result<Change, String> {
        let n = &self.nodes[i];
        if n.parent == NONE {
            return Err(tr("The whole document has nothing to move past.").to_string());
        }
        let p = n.parent as usize;
        let sibs = self.children(p);
        let to = n.index as i64 + i64::from(delta);
        if to < 0 || to as usize >= sibs.len() {
            return Err(tr("It is already at the end.").to_string());
        }
        let other = sibs[to as usize];
        let (a, b) = (&self.nodes[i], &self.nodes[other]);
        let edits = vec![edit(a.start(), a.stop(), &self.text[b.start()..b.stop()]), edit(b.start(), b.stop(), &self.text[a.start()..a.stop()])];
        let mut path = self.path_of(p);
        path.push(if a.has_key() { Seg::Key(self.key_text(i)) } else { Seg::Index(to as usize) });
        Ok((edits, Some(path)))
    }
}

/// The text with the edits made (they must not overlap).
pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|e| (e.start, e.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in sorted {
        out.push_str(&text[at..e.start]);
        out.push_str(&e.text);
        at = e.end;
    }
    out.push_str(&text[at..]);
    out
}

/// The one change that turns `old` into `new`: what's left after the start and end they share.
pub fn minimal(old: &str, new: &str) -> Edit {
    let (o, n) = (old.as_bytes(), new.as_bytes());
    let mut p = o.iter().zip(n).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(p) || !new.is_char_boundary(p) {
        p -= 1;
    }
    let room = o.len().min(n.len()) - p;
    let mut s = o.iter().rev().zip(n.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(o.len() - s) || !new.is_char_boundary(n.len() - s) {
        s -= 1;
    }
    edit(p, o.len() - s, &new[p..n.len() - s])
}

/// Where a byte is, as the line and the character along it.
pub fn line_col(text: &str, off: usize) -> (usize, usize) {
    let before = &text[..off];
    let line = before.bytes().filter(|b| *b == b'\n').count();
    let start = before.rfind('\n').map_or(0, |p| p + 1);
    (line, text[start..off].chars().count())
}

/// The byte a line and a character along it are at.
pub fn offset_of(text: &str, line: usize, col: usize) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(p) => start += p + 1,
            None => return text.len(),
        }
    }
    let row = &text[start..];
    let row = &row[..row.find('\n').unwrap_or(row.len())];
    start + row.char_indices().nth(col).map_or(row.len(), |(b, _)| b)
}

// ---------- What a value can be set to ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Bool,
    Null,
}

impl Kind {
    pub fn of(ty: Ty) -> Self {
        match ty {
            Ty::Number => Kind::Number,
            Ty::Bool => Kind::Bool,
            Ty::Null => Kind::Null,
            _ => Kind::Text,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Text => "string",
            Kind::Number => "number",
            Kind::Bool => "true/false",
            Kind::Null => "null",
        }
    }
}

/// What typed text becomes as a value of the chosen kind, or why it can't.
pub fn literal_for(kind: Kind, input: &str) -> Result<String, String> {
    match kind {
        Kind::Text => Ok(spans::escape(input)),
        Kind::Number => {
            let t = input.trim();
            if spans::is_number(t) { Ok(t.to_string()) } else { Err(tr("That isn't a number JSON can hold, such as 12, -3.5 or 1e6.").to_string()) }
        }
        Kind::Bool => match input.trim().to_lowercase().as_str() {
            "true" => Ok("true".into()),
            "false" => Ok("false".into()),
            _ => Err(tr("Type true or false.").to_string()),
        },
        Kind::Null => Ok("null".into()),
    }
}

/// The text a value starts out as when edited.
pub fn edit_text(tree: &Tree<'_>, i: usize) -> String {
    let n = &tree.nodes[i];
    match n.ty {
        Ty::String => spans::unescape(tree.slice(n.value)),
        _ => tree.slice(n.value).to_string(),
    }
}

// ---------- Paths ----------

fn is_identifier(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_' || f == '$') && c.all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '$')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathStyle {
    JsonPath,
    Jq,
    JavaScript,
}

pub fn path_text(path: &[Seg], style: PathStyle) -> String {
    let mut out = match style {
        PathStyle::JsonPath => "$".to_string(),
        PathStyle::Jq => String::new(),
        PathStyle::JavaScript => String::new(),
    };
    for (n, seg) in path.iter().enumerate() {
        match (seg, style) {
            (Seg::Index(i), _) => {
                if style == PathStyle::JavaScript && n == 0 {
                    out.push_str("data");
                }
                if style == PathStyle::Jq && n == 0 {
                    out.push('.');
                }
                out.push_str(&format!("[{i}]"));
            }
            (Seg::Key(k), PathStyle::JsonPath) => {
                if is_identifier(k) { out.push_str(&format!(".{k}")) } else { out.push_str(&format!("['{}']", k.replace('\\', "\\\\").replace('\'', "\\'"))) }
            }
            (Seg::Key(k), PathStyle::Jq) => {
                if is_identifier(k) { out.push_str(&format!(".{k}")) } else if n == 0 { out.push_str(&format!(".[{}]", spans::escape(k))) } else { out.push_str(&format!("[{}]", spans::escape(k))) }
            }
            (Seg::Key(k), PathStyle::JavaScript) => {
                if is_identifier(k) {
                    if n > 0 { out.push('.') }
                    out.push_str(k);
                } else {
                    if n == 0 { out.push_str("data") }
                    out.push_str(&format!("[{}]", spans::escape(k)));
                }
            }
        }
    }
    match style {
        PathStyle::Jq if out.is_empty() => ".".into(),
        PathStyle::JavaScript if out.is_empty() => "data".into(),
        _ => out,
    }
}

// ---------- Search ----------

/// Which values match a search: its key or (for a value that isn't a container) its text, ignoring case.
pub fn matches(tree: &Tree<'_>, query: &str) -> Vec<bool> {
    let q = query.to_lowercase();
    let has = |s: &str| if s.is_ascii() && q.is_ascii() { contains_ci(s, &q) } else { s.to_lowercase().contains(&q) };
    tree.nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            (n.has_key() && has(&tree.key_text(i)))
                || match n.ty {
                    Ty::Object | Ty::Array => false,
                    Ty::String => has(&spans::unescape(tree.slice(n.value))),
                    _ => has(tree.slice(n.value)),
                }
        })
        .collect()
}

fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle_lower.as_bytes());
    n.is_empty() || (h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)))
}

/// The values to show for a search: each that matches, with all the containers around it.
pub fn keep_for(tree: &Tree<'_>, found: &[bool]) -> Vec<bool> {
    let mut keep = vec![false; tree.nodes.len()];
    for (i, hit) in found.iter().enumerate() {
        let mut at = i;
        if !*hit || keep[i] {
            continue;
        }
        loop {
            if keep[at] && at != i {
                break;
            }
            keep[at] = true;
            match tree.nodes[at].parent {
                NONE => break,
                p => at = p as usize,
            }
        }
    }
    keep
}

// ---------- GeoJSON ----------

/// The `"type"` of the top-level object, if it has one that is a string (read without reading everything).
pub fn top_level_type(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0, 0usize);
    let string_end = |from: usize| {
        let mut j = from + 1;
        while j < b.len() && b[j] != b'"' {
            j += if b[j] == b'\\' { 2 } else { 1 };
        }
        j
    };
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..].find("*/").map_or(b.len(), |p| i + 2 + p + 2);
                continue;
            }
            b'"' => {
                let end = string_end(i);
                let rest = text.get(end + 1..)?.trim_start();
                if depth == 1 && rest.starts_with(':') && text.get(i..=end)? == "\"type\"" {
                    let value = rest[1..].trim_start();
                    let inner = value.strip_prefix('"')?;
                    return Some(inner[..inner.find('"')?].to_string());
                }
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether the text is GeoJSON, going by its top-level type.
pub fn is_geojson(text: &str) -> bool {
    matches!(top_level_type(text).as_deref(), Some("FeatureCollection" | "Feature" | "Point" | "MultiPoint" | "LineString" | "MultiLineString" | "Polygon" | "MultiPolygon" | "GeometryCollection"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, f: impl Fn(&Tree<'_>) -> Result<Change, String>) -> String {
        let parsed = spans::parse(text).unwrap();
        let tree = Tree { text, nodes: &parsed.nodes };
        let (edits, _) = f(&tree).unwrap();
        let out = apply(text, &edits);
        assert!(spans::parse(&out).is_ok(), "{out}");
        out
    }

    fn at(text: &str, path: &[Seg]) -> usize {
        let p = spans::parse(text).unwrap();
        Tree { text, nodes: &p.nodes }.find(path).unwrap()
    }

    fn key(k: &str) -> Seg {
        Seg::Key(k.into())
    }

    const DOC: &str = "{\n  // keep me\n  \"a\": 1, // one\n  \"b\": [1, 2, 3],\n  \"c\": {\"x\": true}\n}\n";

    #[test]
    fn set_value_changes_only_the_value() {
        let p = spans::parse(DOC).unwrap();
        let t = Tree { text: DOC, nodes: &p.nodes };
        let out = apply(DOC, &t.set_value(t.find(&[key("a")]).unwrap(), "\"new\""));
        assert_eq!(out, DOC.replace("\"a\": 1", "\"a\": \"new\""));
        assert_eq!(minimal(DOC, &out), edit(DOC.find("1,").unwrap(), DOC.find("1,").unwrap() + 1, "\"new\""));
    }

    #[test]
    fn rename_keeps_everything_else() {
        let p = spans::parse(DOC).unwrap();
        let t = Tree { text: DOC, nodes: &p.nodes };
        let out = apply(DOC, &t.rename_key(t.find(&[key("b")]).unwrap(), "q\"z").unwrap());
        assert_eq!(out, DOC.replace("\"b\"", "\"q\\\"z\""));
    }

    #[test]
    fn delete_whole_lines_and_commas() {
        let out = run(DOC, |t| t.delete(at(DOC, &[key("a")])));
        assert_eq!(out, "{\n  // keep me\n  \"b\": [1, 2, 3],\n  \"c\": {\"x\": true}\n}\n");
        // The last member takes the comma before it along, so the JSON stays strict.
        let out = run(DOC, |t| t.delete(at(DOC, &[key("c")])));
        assert_eq!(out, "{\n  // keep me\n  \"a\": 1, // one\n  \"b\": [1, 2, 3]\n}\n");
        // Inline elements.
        let out = run(DOC, |t| t.delete(at(DOC, &[key("b"), Seg::Index(1)])));
        assert!(out.contains("[1, 3]"), "{out}");
        let out = run(DOC, |t| t.delete(at(DOC, &[key("b"), Seg::Index(2)])));
        assert!(out.contains("[1, 2]"), "{out}");
        let out = run(DOC, |t| t.delete(at(DOC, &[key("c"), key("x")])));
        assert!(out.contains("\"c\": {}"), "{out}");
        let text = "[1, 2,]";
        let out = run(text, |t| t.delete(at(text, &[Seg::Index(1)])));
        assert_eq!(out, "[1,]");
    }

    #[test]
    fn add_after_follows_the_layout() {
        let out = run(DOC, |t| t.add_after(at(DOC, &[key("a")])));
        assert!(out.contains("\"a\": 1, // one\n  \"new_key\": null,\n  \"b\""), "{out}");
        let out = run(DOC, |t| t.add_after(at(DOC, &[key("c")])));
        assert!(out.contains("\"c\": {\"x\": true},\n  \"new_key\": null\n}"), "{out}");
        let out = run(DOC, |t| t.add_after(at(DOC, &[key("b"), Seg::Index(0)])));
        assert!(out.contains("[1, null, 2, 3]"), "{out}");
        let (edits, sel) = {
            let p = spans::parse(DOC).unwrap();
            Tree { text: DOC, nodes: &p.nodes }.add_after(at(DOC, &[key("b"), Seg::Index(0)])).unwrap()
        };
        assert!(!edits.is_empty());
        assert_eq!(sel, Some(vec![key("b"), Seg::Index(1)]));
    }

    #[test]
    fn add_child_to_empty_and_full_containers() {
        let text = "{\n    \"a\": {},\n    \"l\": [\n        1\n    ]\n}";
        let out = run(text, |t| t.add_child(at(text, &[key("a")])));
        assert_eq!(out, "{\n    \"a\": {\n        \"new_key\": null\n    },\n    \"l\": [\n        1\n    ]\n}");
        let out = run(text, |t| t.add_child(at(text, &[key("l")])));
        assert_eq!(out, "{\n    \"a\": {},\n    \"l\": [\n        1,\n        null\n    ]\n}");
        let out = run("[]", |t| t.add_child(0));
        assert_eq!(out, "[null]");
        let out = run("{\"k\": 1}", |t| t.add_child(0));
        assert_eq!(out, "{\"k\": 1, \"new_key\": null}");
    }

    #[test]
    fn duplicate_and_move() {
        let out = run(DOC, |t| t.duplicate(at(DOC, &[key("a")])));
        assert!(out.contains("\"a\": 1, // one\n  \"a_copy\": 1,\n"), "{out}");
        let out = run(DOC, |t| t.move_by(at(DOC, &[key("b")]), 1));
        assert!(out.find("\"c\"").unwrap() < out.find("\"b\"").unwrap(), "{out}");
        assert!(out.contains("// keep me") && out.contains("// one"));
        let out = run("[1, 22, 333]", |t| t.move_by(at("[1, 22, 333]", &[Seg::Index(0)]), 1));
        assert_eq!(out, "[22, 1, 333]");
        let p = spans::parse("[1]").unwrap();
        assert!(Tree { text: "[1]", nodes: &p.nodes }.move_by(1, -1).is_err());
    }

    #[test]
    fn indent_is_detected() {
        let tabs = "{\n\t\"a\": {\n\t\t\"b\": 1\n\t}\n}";
        let p = spans::parse(tabs).unwrap();
        assert_eq!(Tree { text: tabs, nodes: &p.nodes }.indent_unit(), "\t");
        let p = spans::parse(DOC).unwrap();
        assert_eq!(Tree { text: DOC, nodes: &p.nodes }.indent_unit(), "  ");
    }

    #[test]
    fn literals_are_checked() {
        assert_eq!(literal_for(Kind::Text, "a\"b\n").unwrap(), "\"a\\\"b\\n\"");
        assert!(literal_for(Kind::Number, "12abc").is_err());
        assert_eq!(literal_for(Kind::Number, " -1.5e3 ").unwrap(), "-1.5e3");
        assert!(literal_for(Kind::Bool, "yes").is_err());
        assert_eq!(literal_for(Kind::Bool, "TRUE").unwrap(), "true");
    }

    #[test]
    fn paths_in_three_styles() {
        let path = [key("a"), key("b c"), Seg::Index(3)];
        assert_eq!(path_text(&path, PathStyle::JsonPath), "$.a['b c'][3]");
        assert_eq!(path_text(&path, PathStyle::Jq), ".a[\"b c\"][3]");
        assert_eq!(path_text(&path, PathStyle::JavaScript), "a[\"b c\"][3]");
        assert_eq!(path_text(&[key("a"), key("b"), Seg::Index(3)], PathStyle::JavaScript), "a.b[3]");
        assert_eq!(path_text(&[], PathStyle::Jq), ".");
        assert_eq!(path_text(&[Seg::Index(0)], PathStyle::Jq), ".[0]");
        assert_eq!(path_text(&[Seg::Index(0), key("x")], PathStyle::JavaScript), "data[0].x");
    }

    #[test]
    fn search_keeps_parents() {
        let p = spans::parse(DOC).unwrap();
        let t = Tree { text: DOC, nodes: &p.nodes };
        let found = matches(&t, "TRUE");
        let keep = keep_for(&t, &found);
        let kept: Vec<String> = (0..t.nodes.len()).filter(|i| keep[*i]).map(|i| t.key_text(i)).collect();
        assert_eq!(kept, ["", "c", "x"]);
        assert_eq!(matches(&t, "b").iter().filter(|m| **m).count(), 1);
    }

    #[test]
    fn find_and_offsets() {
        let p = spans::parse(DOC).unwrap();
        let t = Tree { text: DOC, nodes: &p.nodes };
        let i = t.find(&[key("b"), Seg::Index(2)]).unwrap();
        assert_eq!(t.value_text(i), "3");
        assert_eq!(t.path_of(i), vec![key("b"), Seg::Index(2)]);
        assert_eq!(t.at_offset(DOC.find("3]").unwrap()), Some(i));
        assert_eq!(t.at_offset(DOC.find("\"x\"").unwrap() + 1), t.find(&[key("c"), key("x")]));
        let off = DOC.find("2,").unwrap();
        let (l, c) = line_col(DOC, off);
        assert_eq!(offset_of(DOC, l, c), off);
        assert_eq!(line_col("a\u{e9}\nb\u{e9}x", 5), (1, 1));
        assert_eq!(offset_of("a\u{e9}\nb\u{e9}x", 1, 2), 7);
    }

    #[test]
    fn geojson_is_told_by_its_top_level_type() {
        assert!(is_geojson(r#"{"features": [{"type": "Feature"}], "type": "FeatureCollection"}"#));
        assert!(is_geojson("// c\n{\"type\":\"Point\",\"coordinates\":[1,2]}"));
        assert!(!is_geojson(r#"{"a": {"type": "Feature"}}"#));
        assert!(!is_geojson(r#"{"type": "module", "name": "x"}"#));
        assert!(!is_geojson("[1]"));
    }
}

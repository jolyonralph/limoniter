//! Where the values of a YAML or TOML tree really are in the file, so the tree can edit them as small changes to the
//! text (as it does JSON), keeping the file's comments, order and layout.
//!
//! The tree itself is drawn from the file read into JSON text (see `json_view`). This module scans the real text a
//! second time (`yaml_src`, `toml_src`), finds each value's place, and lines the two up node by node. If they don't
//! line up (something the scanner doesn't understand), there is no map and the tree stays read-only, so a wrong
//! edit can never be made. Values that are better left alone (anchors, aliases, block text, multi-line text) are
//! locked, each with the reason, which the tree shows as a tooltip.

use crate::i18n::tr;
use crate::json_edit::{Change, Edit, Seg, Tree};
use crate::json_spans::{NONE, Node, Ty};
use crate::json_view::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Yaml,
    Toml,
}

/// Why a value can't be changed from the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Has an anchor (`&name`) that aliases may point to.
    Anchor,
    /// Is an alias (`*name`) of another value.
    Alias,
    /// Is a copy made by an alias, so it isn't in the text at all.
    Copied,
    /// Has a tag (`!!str`).
    Tag,
    /// A `|` or `>` block of text.
    Block,
    /// Text that runs over several lines.
    MultiLine,
    /// A table made by dotted keys on several lines.
    Dotted,
}

/// What an edit does, for asking whether a lock stops it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Value,
    Rename,
    /// Delete, add after, duplicate, move.
    Structure,
    /// Add inside.
    Inside,
}

impl Lock {
    pub fn why(self) -> String {
        match self {
            Lock::Anchor => tr("This value has an anchor (&name) that other places may point to, so the tree leaves it alone. Edit it in the text."),
            Lock::Alias => tr("This is an alias (*name) of another value. Change the value it points to, or edit the text."),
            Lock::Copied => tr("This is a copy made by an alias, so it isn't in the text. Change the value the alias points to."),
            Lock::Tag => tr("This value has a tag (such as !!str), so the tree leaves it alone. Edit it in the text."),
            Lock::Block => tr("This is a block of text (| or >). Edit it in the text."),
            Lock::MultiLine => tr("This text runs over several lines. Edit it in the text."),
            Lock::Dotted => tr("This table is made by dotted keys on several lines. Edit the keys inside it."),
        }
        .to_string()
    }

    pub fn blocks(self, what: Kind) -> bool {
        match self {
            Lock::Anchor | Lock::Copied | Lock::Tag => true,
            Lock::Alias | Lock::Block | Lock::MultiLine => what == Kind::Value,
            Lock::Dotted => matches!(what, Kind::Rename | Kind::Inside),
        }
    }
}

/// How a scalar is written, so a new value can be written alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Plain,
    Single,
    Double,
}

/// A TOML table's header line and what belongs under it.
#[derive(Clone, Debug, Default)]
pub struct Section {
    /// From the `[` to the last `]`.
    pub header: (usize, usize),
    /// Each name in the header, quotes and all.
    pub segs: Vec<(usize, usize)>,
    /// The end of the last `key = value` under the header (the header's own end if there is none).
    pub body_end: usize,
    /// A `[[name]]` element.
    pub array_item: bool,
}

/// Where one value is in the real text.
#[derive(Clone, Debug, Default)]
pub struct Info {
    /// False for what has no text of its own (a copy made by an alias).
    pub valid: bool,
    /// The key as written, quotes and all (for TOML the last name of a dotted key).
    pub key: Option<(usize, usize)>,
    /// The value as written. For a block collection, from its first entry to its last.
    pub value: (usize, usize),
    /// The whole member: key, value and what is between (a list item starts at its dash).
    pub entry: (usize, usize),
    /// Just after the `:` or `-` that leads into the value (YAML), 0 if none.
    pub lead_end: usize,
    pub lock: Option<Lock>,
    pub style: Style,
    /// Inside `[ ]` or `{ }`, or is a flow or inline collection itself.
    pub flow: bool,
    /// A YAML `key:` with nothing after it.
    pub empty: bool,
    pub section: Option<Section>,
    /// A TOML table that only exists because of the headers or dotted keys under it.
    pub implied: bool,
}

/// What the scanners make: the tree of the real text, in the same order as the JSON tree.
pub struct SNode {
    pub ty: Ty,
    pub alias: bool,
    pub children: u32,
    /// The index after the last descendant.
    pub end: u32,
    pub key_text: Option<String>,
    pub info: Info,
}

pub struct SrcMap {
    pub format: Format,
    pub infos: Vec<Info>,
}

impl SrcMap {
    /// Reads the real text and lines it up with the JSON tree made from it; None if they don't match.
    pub fn build(format: Format, text: &str, json_text: &str, nodes: &[Node]) -> Option<SrcMap> {
        let scanned = match format {
            Format::Yaml => crate::yaml_src::scan(text)?,
            Format::Toml => crate::toml_src::scan(text)?,
        };
        let mut infos = vec![Info::default(); nodes.len()];
        align(json_text, nodes, &scanned, 0, 0, &mut infos, 0)?;
        Some(SrcMap { format, infos })
    }

    /// The part of the text a value takes up, for finding the value under the caret.
    fn reach(info: &Info) -> (usize, usize) {
        match &info.section {
            Some(s) => (s.header.0, s.body_end.max(s.header.1)),
            None => info.entry,
        }
    }

    /// Where the value starts in the text.
    pub fn start_of(&self, node: usize) -> Option<usize> {
        let info = self.infos.get(node)?;
        info.valid.then(|| Self::reach(info).0)
    }

    /// The deepest value whose text covers this byte.
    pub fn node_at(&self, off: usize) -> Option<usize> {
        let mut best: Option<(usize, usize)> = None;
        for (i, info) in self.infos.iter().enumerate() {
            if !info.valid || info.implied && info.section.is_none() {
                continue;
            }
            let (from, to) = Self::reach(info);
            if from <= off && off <= to && best.is_none_or(|(f, _)| from >= f) {
                best = Some((from, i));
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn lock_of(&self, node: usize) -> Option<Lock> {
        self.infos.get(node).and_then(|i| i.lock)
    }
}

/// Lines the scanned tree up with the JSON one, recursively; gives up (None) at the first difference.
fn align(json_text: &str, json: &[Node], scanned: &[SNode], j: usize, s: usize, infos: &mut [Info], depth: usize) -> Option<()> {
    if depth > 400 {
        return None;
    }
    let (jn, sn) = (&json[j], &scanned[s]);
    if sn.alias {
        // The JSON tree holds a copy of what the alias points to: it has no text of its own.
        infos[j] = Info { lock: Some(Lock::Alias), ..sn.info.clone() };
        for copy in &mut infos[j + 1..jn.end as usize] {
            *copy = Info { valid: false, lock: Some(Lock::Copied), ..Info::default() };
        }
        return Some(());
    }
    if jn.is_container() != (sn.ty.is_container()) || (jn.is_container() && jn.ty != sn.ty) {
        return None;
    }
    if jn.has_key() != sn.key_text.is_some() {
        return None;
    }
    if let Some(k) = &sn.key_text
        && crate::json_spans::unescape(&json_text[jn.key.0 as usize..jn.key.1 as usize]) != *k
    {
        return None;
    }
    if jn.children != sn.children {
        return None;
    }
    infos[j] = sn.info.clone();
    let (mut jc, mut sc) = (j + 1, s + 1);
    for _ in 0..jn.children {
        align(json_text, json, scanned, jc, sc, infos, depth + 1)?;
        jc = json[jc].end as usize;
        sc = scanned[sc].end as usize;
    }
    Some(())
}

// ---------- Writing values and keys ----------

/// JSON-style quotes around text (valid as YAML double quotes and as TOML basic strings, after `fix_toml`).
fn double_quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()).replace('\u{7f}', "\\u007F")
}

fn single_quoted(text: &str) -> Option<String> {
    (!text.chars().any(|c| c.is_control() || c == '\'')).then(|| format!("'{text}'"))
}

/// Whether YAML reads this text, written as it is, as exactly this string.
fn yaml_plain_ok(text: &str, as_key: bool) -> bool {
    use yaml_rust::{Yaml, YamlLoader};
    if text.is_empty() || text != text.trim() || text.chars().any(char::is_control) {
        return false;
    }
    if text.starts_with(['-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`']) || text.ends_with(':') || text.contains(" #") || text.contains(": ") {
        return false;
    }
    let source = if as_key { format!("{text}: 0") } else { format!("- {text}") };
    match YamlLoader::load_from_str(&source).ok().as_deref() {
        Some([Yaml::Hash(h)]) if as_key => h.len() == 1 && h.keys().next() == Some(&Yaml::String(text.to_string())),
        Some([Yaml::Array(a)]) if !as_key => a.len() == 1 && a[0] == Yaml::String(text.to_string()),
        _ => false,
    }
}

/// A string as a YAML or TOML value, in the quoting the old value had if that can still hold it.
pub fn text_literal(format: Format, text: &str, style: Style) -> String {
    match format {
        Format::Yaml => {
            if style == Style::Single && let Some(q) = single_quoted(text) {
                q
            } else if style == Style::Plain && yaml_plain_ok(text, false) {
                text.to_string()
            } else {
                double_quoted(text)
            }
        }
        Format::Toml => {
            if style == Style::Single && !text.contains('\n') && let Some(q) = single_quoted(text) {
                q
            } else {
                double_quoted(text)
            }
        }
    }
}

/// A key as written in YAML or TOML.
pub fn key_literal(format: Format, key: &str) -> String {
    match format {
        Format::Yaml => {
            if yaml_plain_ok(key, true) { key.to_string() } else { double_quoted(key) }
        }
        Format::Toml => {
            if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') { key.to_string() } else { double_quoted(key) }
        }
    }
}

/// What typed text becomes as a value of the chosen kind in this format, or why it can't.
pub fn value_literal(format: Format, kind: crate::json_edit::Kind, input: &str, style: Style, old: &str) -> Result<String, String> {
    use crate::json_edit::Kind as K;
    match kind {
        K::Text => {
            // A TOML date or time stays one if the new text is one too.
            if format == Format::Toml && !old.starts_with(['"', '\'']) && input.parse::<toml::value::Datetime>().is_ok() {
                return Ok(input.to_string());
            }
            Ok(text_literal(format, input, style))
        }
        K::Null if format == Format::Toml => Err(tr("TOML has no null. Use an empty string, or take the key out.").to_string()),
        other => crate::json_edit::literal_for(other, input),
    }
}

// ---------- The edits ----------

fn edit(start: usize, end: usize, text: impl Into<String>) -> Edit {
    Edit { start, end, text: text.into() }
}

pub struct Ctx<'a> {
    pub format: Format,
    /// The real text.
    pub text: &'a str,
    /// The tree of the JSON made from it.
    pub json: Tree<'a>,
    pub infos: &'a [Info],
}

impl Ctx<'_> {
    fn ls(&self, off: usize) -> usize {
        self.text[..off].rfind('\n').map_or(0, |p| p + 1)
    }

    fn eol(&self, off: usize) -> usize {
        self.text[off..].find('\n').map_or(self.text.len(), |p| off + p)
    }

    fn starts_line(&self, off: usize) -> bool {
        self.text[self.ls(off)..off].chars().all(|c| c == ' ' || c == '\t')
    }

    /// The whitespace a line starts with (if the byte is the first thing on it), or as many spaces as come before it.
    fn lead(&self, off: usize) -> String {
        let before = &self.text[self.ls(off)..off];
        if before.chars().all(|c| c == ' ' || c == '\t') { before.to_string() } else { " ".repeat(before.chars().count()) }
    }

    fn info(&self, node: usize) -> &Info {
        &self.infos[node]
    }

    fn member_text(&self, parent: usize, key: Option<&str>) -> String {
        match (self.format, key) {
            (Format::Yaml, Some(k)) => format!("{}: null", key_literal(Format::Yaml, k)),
            (Format::Yaml, None) => "null".into(),
            (Format::Toml, Some(k)) => format!("{} = \"\"", key_literal(Format::Toml, k)),
            (Format::Toml, None) => {
                let _ = parent;
                "\"\"".into()
            }
        }
    }

    fn is_map(&self, node: usize) -> bool {
        self.json.nodes[node].ty == Ty::Object
    }

    fn check(&self, node: usize, what: Kind) -> Result<(), String> {
        let info = self.info(node);
        match info.lock {
            Some(lock) if lock.blocks(what) => Err(lock.why()),
            _ => Ok(()),
        }
    }

    /// A key not used yet among a table's members, built from this one.
    fn unused_key(&self, parent: usize, base: &str) -> String {
        let used: Vec<String> = self.json.children(parent).into_iter().map(|c| self.json.key_text(c)).collect();
        let mut name = base.to_string();
        let mut n = 2;
        while used.contains(&name) {
            name = format!("{base}{n}");
            n += 1;
        }
        name
    }

    /// The path of the member that takes the place of one just deleted: the next, else the one before, else the parent.
    fn after_delete(&self, node: usize) -> Vec<Seg> {
        let p = self.json.nodes[node].parent as usize;
        let sibs = self.json.children(p);
        let pos = self.json.nodes[node].index as usize;
        let mut path = self.json.path_of(p);
        let array = self.json.nodes[p].ty == Ty::Array;
        if pos + 1 < sibs.len() {
            // The next one takes this one's place, so in a list it has this one's index.
            path.push(if array { Seg::Index(pos) } else { Seg::Key(self.json.key_text(sibs[pos + 1])) });
        } else if pos > 0 {
            path.push(if array { Seg::Index(pos - 1) } else { Seg::Key(self.json.key_text(sibs[pos - 1])) });
        }
        path
    }

    fn path_with(&self, parent: usize, seg: Seg) -> Vec<Seg> {
        let mut path = self.json.path_of(parent);
        path.push(seg);
        path
    }

    // ----- Setting and renaming -----

    fn set_value(&self, node: usize, kind: crate::json_edit::Kind, input: &str) -> Result<Change, String> {
        if self.json.nodes[node].is_container() {
            return Err(tr("Only a string, number, true, false or null can be set this way.").to_string());
        }
        self.check(node, Kind::Value)?;
        let info = self.info(node);
        let literal = value_literal(self.format, kind, input, info.style, &self.text[info.value.0..info.value.1])?;
        let e = if info.empty { edit(info.value.0, info.value.0, format!(" {literal}")) } else { edit(info.value.0, info.value.1, literal) };
        Ok((vec![e], Some(self.json.path_of(node))))
    }

    fn empty(&self, node: usize, ty: Ty) -> Result<Change, String> {
        self.check(node, Kind::Value)?;
        let info = self.info(node);
        let text = if ty == Ty::Object { "{}" } else { "[]" };
        if info.section.is_some() || info.implied {
            return Err(tr("A table with a header of its own can't be made empty this way. Delete what is inside it instead.").to_string());
        }
        let container = self.json.nodes[node].is_container();
        let e = if container && !info.flow && info.lead_end > 0 {
            edit(info.lead_end, info.value.1, format!(" {text}"))
        } else if info.empty {
            edit(info.value.0, info.value.0, format!(" {text}"))
        } else {
            edit(info.value.0, info.value.1, text)
        };
        Ok((vec![e], Some(self.json.path_of(node))))
    }

    fn rename(&self, node: usize, key: &str) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        if !n.has_key() {
            return Err(tr("Only a member of an object has a key.").to_string());
        }
        self.check(node, Kind::Rename)?;
        let p = n.parent as usize;
        if self.json.children(p).into_iter().any(|c| c != node && self.json.key_text(c) == key) {
            return Err(crate::i18n::tf!("There is already a key called \u{201C}{key}\u{201D} here."));
        }
        let literal = key_literal(self.format, key);
        let info = self.info(node);
        let mut path = self.json.path_of(node);
        if let Some(last) = path.last_mut() {
            *last = Seg::Key(key.to_string());
        }
        let mut edits = Vec::new();
        if self.format == Format::Toml && (info.section.is_some() || n.is_container() && self.has_sections_below(node)) {
            // The name is in the header of this table and of every table under it.
            let depth = self.json.path_of(node).iter().filter(|s| matches!(s, Seg::Key(_))).count() - 1;
            for k in node..n.end as usize {
                if let Some(section) = &self.info(k).section
                    && let Some(&(a, b)) = section.segs.get(depth)
                {
                    edits.push(edit(a, b, literal.clone()));
                }
            }
            if edits.is_empty() {
                return Err(tr("This table has no header of its own to rename.").to_string());
            }
        } else if let Some(span) = info.key {
            edits.push(edit(span.0, span.1, literal));
        } else {
            return Err(tr("Only a member of an object has a key.").to_string());
        }
        Ok((edits, Some(path)))
    }

    fn has_sections_below(&self, node: usize) -> bool {
        (node..self.json.nodes[node].end as usize).any(|k| self.infos[k].section.is_some())
    }
}

/// The change an op makes, as edits of the real text and the path to select afterwards.
pub fn change(ctx: &Ctx<'_>, node: usize, op: &Op) -> Result<Change, String> {
    if !ctx.info(node).valid {
        return Err(Lock::Copied.why());
    }
    match op {
        Op::SetValue(kind, input) => ctx.set_value(node, *kind, input),
        Op::Rename(key) => ctx.rename(node, key),
        Op::Empty(ty) => ctx.empty(node, *ty),
        Op::Delete => ctx.delete(node),
        Op::AddAfter => ctx.add_after(node),
        Op::AddChild => ctx.add_child(node),
        Op::Duplicate => ctx.duplicate(node),
        Op::Move(delta) => ctx.move_by(node, *delta),
    }
}

impl Ctx<'_> {
    // ----- Deleting -----

    fn delete(&self, node: usize) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        if n.parent == NONE {
            return Err(tr("The whole document can't be deleted from the tree.").to_string());
        }
        self.check(node, Kind::Structure)?;
        let info = self.info(node);
        let p = n.parent as usize;
        let sibs = self.json.children(p);
        let pos = n.index as usize;
        let select = self.after_delete(node);
        if self.format == Format::Toml && !info.flow {
            return Ok((self.toml_delete(node), Some(select)));
        }
        let pinfo = self.info(p);
        let mut edits = Vec::new();
        if info.flow {
            edits.extend(self.flow_delete(node, &sibs, pos));
        } else if sibs.len() == 1 && !pinfo.flow {
            // The last one in a block: what holds it is left empty rather than null.
            let text = if self.json.nodes[p].ty == Ty::Object { "{}" } else { "[]" };
            if self.json.nodes[p].parent == NONE {
                edits.push(edit(pinfo.value.0, pinfo.value.1, text));
            } else {
                edits.push(edit(pinfo.lead_end, pinfo.value.1, format!(" {text}")));
            }
            return Ok((edits, Some(self.json.path_of(p))));
        } else if self.starts_line(info.entry.0) {
            let from = self.ls(info.entry.0);
            let eol = self.eol(info.entry.1);
            if eol < self.text.len() {
                edits.push(edit(from, eol + 1, ""));
            } else {
                edits.push(edit(from.saturating_sub(1), eol, ""));
            }
        } else if let Some(&next) = sibs.get(pos + 1) {
            // It starts after a list dash: the next one moves up to take its place.
            edits.push(edit(info.entry.0, self.info(next).entry.0, ""));
        } else {
            let text = if self.json.nodes[p].ty == Ty::Object { "{}" } else { "[]" };
            edits.push(edit(info.entry.0, info.entry.1, text));
        }
        Ok((edits, Some(select)))
    }

    /// Takes a member out of `[ ]` or `{ }`, with a comma, or its line if it has one to itself.
    fn flow_delete(&self, node: usize, sibs: &[usize], pos: usize) -> Vec<Edit> {
        let info = self.info(node);
        let after = info.entry.1;
        let rest = &self.text[after..self.eol(after)];
        let (comma, quiet) = self.quiet_after(rest);
        if self.starts_line(info.entry.0) && quiet {
            let from = self.ls(info.entry.0);
            let eol = self.eol(after);
            return vec![edit(from, (eol + 1).min(self.text.len()), "")];
        }
        let _ = comma;
        if let Some(&next) = sibs.get(pos + 1) {
            vec![edit(info.entry.0, self.info(next).entry.0, "")]
        } else if pos > 0 {
            vec![edit(self.info(sibs[pos - 1]).entry.1, info.entry.1, "")]
        } else {
            vec![edit(info.entry.0, info.entry.1, "")]
        }
    }

    /// For the rest of a line after a member: whether it starts with a comma, and whether nothing but that and a
    /// comment is left.
    fn quiet_after(&self, rest: &str) -> (bool, bool) {
        let t = rest.trim_start_matches([' ', '\t']);
        let (comma, t) = match t.strip_prefix(',') {
            Some(r) => (true, r.trim_start_matches([' ', '\t'])),
            None => (false, t),
        };
        (comma, t.is_empty() || t.starts_with('#'))
    }

    // ----- Adding -----

    /// The edits that put a new member after this one, laid out like it.
    fn insert_after(&self, node: usize, member: &str) -> Vec<Edit> {
        let info = self.info(node);
        let end = info.entry.1;
        if info.flow {
            let rest = &self.text[end..self.eol(end)];
            let (comma, quiet) = self.quiet_after(rest);
            if self.starts_line(info.entry.0) && quiet {
                let lead = self.lead(info.entry.0);
                let eol = self.eol(end);
                return if comma {
                    vec![edit(eol, eol, format!("\n{lead}{member},"))]
                } else {
                    vec![edit(end, end, ","), edit(eol, eol, format!("\n{lead}{member}"))]
                };
            }
            return vec![edit(end, end, format!(", {member}"))];
        }
        let lead = self.lead(info.entry.0);
        let eol = self.eol(end);
        vec![edit(eol, eol, format!("\n{lead}{}", self.block_member(node, member)))]
    }

    /// A new member as a line of a block: a list item has its dash, and a dotted TOML key its prefix.
    fn block_member(&self, node: usize, member: &str) -> String {
        let info = self.info(node);
        match self.format {
            Format::Yaml if self.json.nodes[self.json.nodes[node].parent as usize].ty == Ty::Array => format!("- {member}"),
            Format::Toml => match info.key {
                Some(key) => format!("{}{member}", &self.text[info.entry.0..key.0]),
                None => member.to_string(),
            },
            _ => member.to_string(),
        }
    }

    fn add_after(&self, node: usize) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        if n.parent == NONE {
            return Err(tr("There is nothing beside the whole document; add inside it instead.").to_string());
        }
        self.check(node, Kind::Structure)?;
        let p = n.parent as usize;
        let info = self.info(node);
        if self.format == Format::Toml && !info.flow && (info.section.is_some() || info.implied) {
            return self.toml_add_table_after(node);
        }
        let is_map = self.is_map(p);
        let key = is_map.then(|| self.unused_key(p, "new_key"));
        let member = self.member_text(p, key.as_deref());
        let seg = match &key {
            Some(k) => Seg::Key(k.clone()),
            None => Seg::Index(n.index as usize + 1),
        };
        Ok((self.insert_after(node, &member), Some(self.path_with(p, seg))))
    }

    fn add_child(&self, node: usize) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        if !n.is_container() {
            return Err(tr("Only an object or an array can hold members.").to_string());
        }
        self.check(node, Kind::Inside)?;
        let info = self.info(node);
        // A table with a header (or the whole file) takes a new line; an inline table or array, new text inside it.
        if self.format == Format::Toml && (info.section.is_some() || info.implied || n.parent == NONE) {
            return self.toml_add_child(node);
        }
        let key = self.is_map(node).then(|| self.unused_key(node, "new_key"));
        let member = self.member_text(node, key.as_deref());
        let seg = match &key {
            Some(k) => Seg::Key(k.clone()),
            None => Seg::Index(n.children as usize),
        };
        let path = self.path_with(node, seg);
        if n.children > 0 {
            let last = *self.json.children(node).last().expect("has children");
            return Ok((self.insert_after(last, &member), Some(path)));
        }
        // Empty: inside the brackets.
        Ok((vec![edit(info.value.0 + 1, info.value.0 + 1, member)], Some(path)))
    }

    fn duplicate(&self, node: usize) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        if n.parent == NONE {
            return Err(tr("The whole document can't be duplicated from the tree.").to_string());
        }
        self.check(node, Kind::Structure)?;
        let info = self.info(node);
        if info.section.is_some() || info.implied {
            return Err(tr("A table with a header of its own can't be duplicated from the tree.").to_string());
        }
        if let Some(bad) = (node..n.end as usize).find(|k| matches!(self.infos[*k].lock, Some(Lock::Anchor | Lock::Copied | Lock::Tag))) {
            let _ = bad;
            return Err(tr("This holds an anchor or an alias, which can't be copied without changing what they point to.").to_string());
        }
        let p = n.parent as usize;
        let mut text = self.text[info.entry.0..info.entry.1].to_string();
        let key = match info.key {
            Some(span) if self.is_map(p) => {
                let new = self.unused_key(p, &format!("{}_copy", self.json.key_text(node)));
                let (a, b) = (span.0 - info.entry.0, span.1 - info.entry.0);
                text.replace_range(a..b, &key_literal(self.format, &new));
                Some(new)
            }
            _ => None,
        };
        let seg = match key {
            Some(k) => Seg::Key(k),
            None => Seg::Index(n.index as usize + 1),
        };
        // For a block the text needs no dash or prefix added: the entry already has them.
        let edits = if info.flow {
            self.insert_after(node, &text)
        } else {
            let lead = self.lead(info.entry.0);
            let eol = self.eol(info.entry.1);
            vec![edit(eol, eol, format!("\n{lead}{text}"))]
        };
        Ok((edits, Some(self.path_with(p, seg))))
    }

    /// The end of a block member, taking in a comment after it on its last line (not for members of `[ ]` or `{ }`).
    fn end_with_comment(&self, info: &Info) -> usize {
        let end = info.entry.1;
        if info.flow {
            return end;
        }
        let rest = self.text[end..self.eol(end)].trim_end();
        if rest.trim_start().starts_with('#') { end + rest.len() } else { end }
    }

    fn move_by(&self, node: usize, delta: i32) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        if n.parent == NONE {
            return Err(tr("The whole document can't be moved.").to_string());
        }
        self.check(node, Kind::Structure)?;
        let p = n.parent as usize;
        let sibs = self.json.children(p);
        let pos = n.index as usize;
        let to = pos as i64 + i64::from(delta);
        if to < 0 || to as usize >= sibs.len() {
            return Err(if delta < 0 { tr("It is already the first one.") } else { tr("It is already the last one.") }.to_string());
        }
        let other = sibs[to as usize];
        self.check(other, Kind::Structure)?;
        let (a, b) = (self.info(node), self.info(other));
        if a.section.is_some() || b.section.is_some() || a.implied || b.implied {
            return Err(tr("Tables with headers of their own can't be moved from the tree. Cut and paste them in the text.").to_string());
        }
        for k in (node..n.end as usize).chain(other..self.json.nodes[other].end as usize) {
            if matches!(self.infos[k].lock, Some(Lock::Anchor | Lock::Copied | Lock::Tag | Lock::Alias)) {
                return Err(tr("This holds an anchor or an alias, and moving it could put an alias before its anchor.").to_string());
            }
        }
        // A comment at the end of a member's last line goes with it.
        let (a_end, b_end) = (self.end_with_comment(a), self.end_with_comment(b));
        let (ta, tb) = (&self.text[a.entry.0..a_end], &self.text[b.entry.0..b_end]);
        let edits = vec![edit(a.entry.0, a_end, tb), edit(b.entry.0, b_end, ta)];
        let mut path = self.json.path_of(node);
        if let Some(Seg::Index(i)) = path.last_mut() {
            *i = to as usize;
        }
        Ok((edits, Some(path)))
    }
}

// ---------- TOML tables ----------

impl Ctx<'_> {
    /// The lines a TOML node takes up, every one of them under it: its own header and body, those of the tables
    /// under it, and the `key = value` lines that make it up.
    fn toml_delete(&self, node: usize) -> Vec<Edit> {
        let end = self.json.nodes[node].end as usize;
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for k in node..end {
            let info = self.info(k);
            if !info.valid || info.flow && k != node {
                continue;
            }
            if let Some(s) = &info.section {
                ranges.push((self.ls(s.header.0), self.line_after(s.body_end.max(s.header.1))));
            } else if !info.implied && info.key.is_some() {
                ranges.push((self.ls(info.entry.0), self.line_after(info.entry.1)));
            }
        }
        ranges.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (a, b) in ranges {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        merged.into_iter().map(|(a, b)| edit(a, b, "")).collect()
    }

    /// The start of the line after the one this byte is on (or the end of the text).
    fn line_after(&self, off: usize) -> usize {
        (self.eol(off) + 1).min(self.text.len())
    }

    /// The text of a header for a table path (`[a.b]`, or `[[a.b]]`).
    fn header_for(&self, path: &[Seg], array: bool) -> String {
        let names: Vec<String> = path.iter().filter_map(|s| if let Seg::Key(k) = s { Some(key_literal(Format::Toml, k)) } else { None }).collect();
        if array { format!("[[{}]]", names.join(".")) } else { format!("[{}]", names.join(".")) }
    }

    /// The end of everything a table is made of, headers of the tables under it included.
    fn subtree_end(&self, node: usize) -> usize {
        (node..self.json.nodes[node].end as usize)
            .filter(|k| self.infos[*k].valid)
            .map(|k| {
                let i = &self.infos[k];
                i.section.as_ref().map_or(i.entry.1, |s| s.body_end.max(s.header.1))
            })
            .max()
            .unwrap_or(0)
    }

    fn toml_add_table_after(&self, node: usize) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        let p = n.parent as usize;
        let info = self.info(node);
        let array_item = info.section.as_ref().is_some_and(|s| s.array_item);
        let at = self.eol(self.subtree_end(node));
        let (header, seg) = if array_item {
            (self.header_for(&self.json.path_of(node), true), Seg::Index(n.index as usize + 1))
        } else {
            if !self.is_map(p) {
                return Err(tr("There is nothing to add beside this table; add inside its parent instead.").to_string());
            }
            let key = self.unused_key(p, "new_table");
            let mut path = self.json.path_of(p);
            path.push(Seg::Key(key.clone()));
            (self.header_for(&path, false), Seg::Key(key))
        };
        Ok((vec![edit(at, at, format!("\n\n{header}"))], Some(self.path_with(p, seg))))
    }

    fn toml_add_child(&self, node: usize) -> Result<Change, String> {
        let n = &self.json.nodes[node];
        let info = self.info(node);
        if n.ty == Ty::Array {
            return Err(tr("Add a table to this list with Add after on one of its tables.").to_string());
        }
        if info.implied && info.section.is_none() {
            return Err(tr("This table has no lines of its own. Add to one of the tables inside it.").to_string());
        }
        let key = self.unused_key(node, "new_key");
        let member = self.member_text(node, Some(&key));
        let path = self.path_with(node, Seg::Key(key));
        let root = n.parent == NONE;
        if root {
            // After the last key before the first header, or at the top if there is none.
            let last = self.json.children(node).into_iter().filter(|c| self.infos[*c].valid && !self.infos[*c].implied && self.infos[*c].section.is_none() && self.infos[*c].key.is_some()).map(|c| self.infos[c].entry.1).max();
            return Ok((match last {
                Some(end) => {
                    let eol = self.eol(end);
                    vec![edit(eol, eol, format!("\n{member}"))]
                }
                None => vec![edit(0, 0, format!("{member}\n"))],
            }, Some(path)));
        }
        let Some(section) = &info.section else {
            return Err(tr("This table has no lines of its own. Add to one of the tables inside it.").to_string());
        };
        let eol = self.eol(section.body_end.max(section.header.1));
        Ok((vec![edit(eol, eol, format!("\n{member}"))], Some(path)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json_edit::Kind as K;
    use crate::json_view::{JsonState, Source};
    use crate::text_buffer::TextBuffer;

    fn buffer(text: &str) -> TextBuffer {
        let mut b = TextBuffer::default();
        b.set_content(text.lines().map(str::to_string).collect());
        b
    }

    fn text(b: &TextBuffer) -> String {
        (0..b.line_count()).map(|i| b.line(i).to_string()).collect::<Vec<_>>().join("\n")
    }

    fn state(b: &TextBuffer, source: Source) -> JsonState {
        let mut s = JsonState::default();
        s.refresh(b, 1, source);
        s
    }

    fn key(k: &str) -> Seg {
        Seg::Key(k.into())
    }

    /// Undoes one step, and lets the tree read the text again, as the window does each frame.
    fn undo(b: &mut TextBuffer, s: &mut JsonState, source: Source) {
        b.undo();
        s.refresh(b, 1, source);
    }

    /// Selects the value at a path and does one op to it, giving the text after.
    fn do_op(b: &mut TextBuffer, s: &mut JsonState, path: &[Seg], op: Op) -> Result<String, String> {
        s.select_path(path.to_vec());
        s.run(b, op)?;
        Ok(text(b))
    }

    const YAML: &str = "# top comment\nname: demo   # trailing\nversion: 1.2\nlist:\n  - a   # first\n  - b\nnested:\n  key: value\nflow: {x: 1, y: [1, 2]}\nquoted: \"hi\"\nsingle: 'it'\nempty:\n";

    #[test]
    fn yaml_values_change_in_place_and_keep_comments_and_undo() {
        let mut b = buffer(YAML);
        let mut s = state(&b, Source::Yaml);
        assert!(s.editable(&b));
        let after = do_op(&mut b, &mut s, &[key("name")], Op::SetValue(K::Text, "new name".into())).unwrap();
        assert_eq!(after, YAML.trim_end_matches('\n').replace("name: demo   # trailing", "name: new name   # trailing"));
        // Text that would read as another type is quoted.
        let after = do_op(&mut b, &mut s, &[key("name")], Op::SetValue(K::Text, "true".into())).unwrap();
        assert!(after.contains("name: \"true\"   # trailing"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("version")], Op::SetValue(K::Number, "2".into())).unwrap();
        assert!(after.contains("\nversion: 2\n"));
        // Quotes the old value had are kept.
        let after = do_op(&mut b, &mut s, &[key("quoted")], Op::SetValue(K::Text, "yo".into())).unwrap();
        assert!(after.contains("quoted: \"yo\"\n"));
        let after = do_op(&mut b, &mut s, &[key("single")], Op::SetValue(K::Text, "it's".into())).unwrap();
        assert!(after.contains("single: \"it's\"\n"), "{after}");
        // A key with nothing after it gets a value.
        let after = do_op(&mut b, &mut s, &[key("empty")], Op::SetValue(K::Number, "5".into())).unwrap();
        assert!(after.ends_with("empty: 5"), "{after}");
        assert!(after.starts_with("# top comment\n"));
        for _ in 0..6 {
            b.undo();
        }
        assert_eq!(text(&b), YAML.trim_end_matches('\n'));
    }

    #[test]
    fn yaml_keys_are_renamed_and_members_added_deleted_and_moved() {
        let mut b = buffer(YAML);
        let mut s = state(&b, Source::Yaml);
        let after = do_op(&mut b, &mut s, &[key("nested")], Op::Rename("inner thing".into())).unwrap();
        assert!(after.contains("\ninner thing:\n  key: value\n"), "{after}");
        assert!(do_op(&mut b, &mut s, &[key("inner thing")], Op::Rename("name".into())).unwrap_err().contains("already"));
        // Add after puts a line under the member (and its comment), indented alike.
        let after = do_op(&mut b, &mut s, &[key("name")], Op::AddAfter).unwrap();
        assert!(after.contains("name: demo   # trailing\nnew_key: null\nversion"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("list"), Seg::Index(0)], Op::AddAfter).unwrap();
        assert!(after.contains("  - a   # first\n  - null\n  - b\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("inner thing")], Op::AddChild).unwrap();
        assert!(after.contains("inner thing:\n  key: value\n  new_key: null\n"), "{after}");
        // Delete takes the lines (and a trailing comment) of the member.
        let after = do_op(&mut b, &mut s, &[key("list"), Seg::Index(0)], Op::Delete).unwrap();
        assert!(after.contains("list:\n  - null\n  - b\n"), "{after}");
        assert!(!after.contains("# first"));
        // Moving swaps two members, and duplicating copies one.
        let after = do_op(&mut b, &mut s, &[key("list"), Seg::Index(1)], Op::Move(-1)).unwrap();
        assert!(after.contains("list:\n  - b\n  - null\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("version")], Op::Duplicate).unwrap();
        assert!(after.contains("version: 1.2\nversion_copy: 1.2\nlist:"), "{after}");
        assert!(after.starts_with("# top comment\n"));
        // Taking out the only member leaves an empty one rather than null.
        let mut b = buffer("a:\n  only: 1\nb: 2\n");
        let mut s = state(&b, Source::Yaml);
        let after = do_op(&mut b, &mut s, &[key("a"), key("only")], Op::Delete).unwrap();
        assert_eq!(after, "a: {}\nb: 2");
    }

    #[test]
    fn yaml_flow_collections_are_edited_between_their_brackets() {
        let mut b = buffer("flow: {x: 1, y: [1, 2]}   # keep\nlist: [a, b]\n");
        let mut s = state(&b, Source::Yaml);
        let after = do_op(&mut b, &mut s, &[key("flow"), key("x")], Op::SetValue(K::Number, "5".into())).unwrap();
        assert!(after.starts_with("flow: {x: 5, y: [1, 2]}   # keep\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("flow"), key("y"), Seg::Index(1)], Op::SetValue(K::Text, "two".into())).unwrap();
        assert!(after.contains("y: [1, two]}"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("flow"), key("y")], Op::AddChild).unwrap();
        assert!(after.contains("y: [1, two, null]}"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("flow"), key("x")], Op::Delete).unwrap();
        assert!(after.starts_with("flow: {y: [1, two, null]}   # keep\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("list")], Op::Empty(Ty::Object)).unwrap();
        assert!(after.contains("\nlist: {}"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("flow"), key("y")], Op::Empty(Ty::Array)).unwrap();
        assert!(after.contains("flow: {y: []}"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("flow"), key("y")], Op::AddChild).unwrap();
        assert!(after.contains("flow: {y: [null]}"), "{after}");
    }

    #[test]
    fn yaml_lists_of_mappings_keep_their_dashes() {
        let src = "steps:\n  - name: one\n    run: a\n  - name: two\n    run: b # c\n";
        let mut b = buffer(src);
        let mut s = state(&b, Source::Yaml);
        let first = [key("steps"), Seg::Index(0)];
        // The first key shares its line with the dash: deleting it moves the next up.
        let after = do_op(&mut b, &mut s, &[key("steps"), Seg::Index(0), key("name")], Op::Delete).unwrap();
        assert_eq!(after, "steps:\n  - run: a\n  - name: two\n    run: b # c");
        undo(&mut b, &mut s, Source::Yaml);
        let after = do_op(&mut b, &mut s, &[key("steps"), Seg::Index(0), key("name")], Op::AddAfter).unwrap();
        assert_eq!(after, "steps:\n  - name: one\n    new_key: null\n    run: a\n  - name: two\n    run: b # c");
        undo(&mut b, &mut s, Source::Yaml);
        let after = do_op(&mut b, &mut s, &first, Op::Duplicate).unwrap();
        assert_eq!(after, "steps:\n  - name: one\n    run: a\n  - name: one\n    run: a\n  - name: two\n    run: b # c");
        undo(&mut b, &mut s, Source::Yaml);
        let after = do_op(&mut b, &mut s, &first, Op::Move(1)).unwrap();
        assert_eq!(after, "steps:\n  - name: two\n    run: b # c\n  - name: one\n    run: a");
    }

    #[test]
    fn yaml_anchors_aliases_and_block_text_are_locked_with_a_reason() {
        let src = "base: &b\n  x: 1\ncopy: *b\nplain: &p text\ntext: |\n  one\n  two\nmulti: first\n  second\nok: 1\ntagged: !!str 5\n";
        let mut b = buffer(src);
        let mut s = state(&b, Source::Yaml);
        assert!(s.editable(&b));
        for (name, lock) in [("base", Lock::Anchor), ("copy", Lock::Alias), ("plain", Lock::Anchor), ("text", Lock::Block), ("multi", Lock::MultiLine), ("tagged", Lock::Tag)] {
            s.select_path(vec![key(name)]);
            let node = s.selected_node().unwrap();
            assert_eq!(s.lock_of(node), Some(lock), "{name}");
        }
        for name in ["plain", "text", "multi", "copy", "tagged"] {
            assert!(do_op(&mut b, &mut s, &[key(name)], Op::SetValue(K::Text, "x".into())).is_err(), "{name}");
        }
        assert_eq!(text(&b), src.trim_end_matches('\n'));
        // What an alias stands for has no text of its own.
        s.select_path(vec![key("copy"), key("x")]);
        let node = s.selected_node().unwrap();
        assert_eq!(s.lock_of(node), Some(Lock::Copied));
        assert!(s.run(&mut b, Op::Delete).is_err());
        // Block and multi-line text can still be renamed, moved and deleted as a whole, the rest is free to edit.
        let after = do_op(&mut b, &mut s, &[key("text")], Op::Rename("body".into())).unwrap();
        assert!(after.contains("body: |\n  one\n  two\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("body")], Op::Delete).unwrap();
        assert!(!after.contains("one") && after.contains("multi: first\n  second\nok: 1"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("multi")], Op::Delete).unwrap();
        assert!(after.contains("plain: &p text\nok: 1"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("ok")], Op::SetValue(K::Number, "9".into())).unwrap();
        assert!(after.contains("ok: 9\n"));
        // An anchor can't be moved, duplicated or deleted, as aliases depend on it.
        assert!(do_op(&mut b, &mut s, &[key("base")], Op::Delete).is_err());
        assert!(do_op(&mut b, &mut s, &[key("base")], Op::Duplicate).is_err());
    }

    #[test]
    fn yaml_it_cant_line_up_stays_read_only() {
        for src in ["a: 1\n---\nb: 2\n", "? complex\n: key\n", "a: [1,\n  2\n"] {
            let b = buffer(src);
            let s = state(&b, Source::Yaml);
            assert!(!s.editable(&b), "{src:?}");
        }
        // Block text in a list and quoted keys are fine.
        let b = buffer("- |\n  x\n- \"k\": 1\n- 'q': [1]\n");
        assert!(state(&b, Source::Yaml).editable(&b));
    }

    #[test]
    fn yaml_the_caret_and_the_selection_follow_each_other() {
        let b = buffer(YAML);
        let mut s = state(&b, Source::Yaml);
        s.select_path(vec![key("nested"), key("key")]);
        let node = s.selected_node().unwrap();
        let map = s.map().expect("a map");
        // Line 8 of the file ("  key: value"), where the value is.
        let at = YAML.find("key: value").unwrap();
        assert_eq!(map.node_at(at + 6), Some(node));
        assert_eq!(map.start_of(node), Some(at));
    }

    const TOML: &str = "# Config\ntitle = \"demo\" # the title\n\n[server]\nhost = \"localhost\"\nport = 8080  # the port\ntags = [\"a\", \"b\"]\nlimits = { cpu = 2, mem = 4 }\n\n[[plugin]]\nname = \"x\"\n\n[[plugin]]\nname = \"y\"\n\n[server.tls]\non = true\n\n[a]\nb.c = 1\n";

    #[test]
    fn toml_values_change_in_place_and_keep_comments_and_undo() {
        let mut b = buffer(TOML);
        let mut s = state(&b, Source::Toml);
        assert!(s.editable(&b), "the scanner should line up with the TOML reader");
        let after = do_op(&mut b, &mut s, &[key("server"), key("port")], Op::SetValue(K::Number, "9090".into())).unwrap();
        assert!(after.contains("port = 9090  # the port\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("title")], Op::SetValue(K::Text, "a \"b\"".into())).unwrap();
        assert!(after.contains("title = \"a \\\"b\\\"\" # the title\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("tags"), Seg::Index(1)], Op::SetValue(K::Text, "z".into())).unwrap();
        assert!(after.contains("tags = [\"a\", \"z\"]"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("limits"), key("cpu")], Op::SetValue(K::Number, "16".into())).unwrap();
        assert!(after.contains("limits = { cpu = 16, mem = 4 }"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("a"), key("b"), key("c")], Op::SetValue(K::Bool, "true".into())).unwrap();
        assert!(after.ends_with("[a]\nb.c = true"), "{after}");
        assert!(do_op(&mut b, &mut s, &[key("title")], Op::SetValue(K::Null, String::new())).unwrap_err().contains("no null"));
        for _ in 0..5 {
            b.undo();
        }
        assert_eq!(text(&b), TOML.trim_end_matches('\n'));
    }

    #[test]
    fn toml_keys_are_renamed_added_deleted_and_moved() {
        let mut b = buffer(TOML);
        let mut s = state(&b, Source::Toml);
        let after = do_op(&mut b, &mut s, &[key("server"), key("host")], Op::Rename("hostname".into())).unwrap();
        assert!(after.contains("hostname = \"localhost\"\nport"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("port")], Op::AddAfter).unwrap();
        assert!(after.contains("port = 8080  # the port\nnew_key = \"\"\ntags"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server")], Op::AddChild).unwrap();
        assert!(after.contains("limits = { cpu = 2, mem = 4 }\nnew_key2 = \"\"\n\n[[plugin]]"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("title")], Op::Delete).unwrap();
        assert!(after.starts_with("# Config\n\n[server]"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("tags"), Seg::Index(0)], Op::Delete).unwrap();
        assert!(after.contains("tags = [\"b\"]"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("limits"), key("cpu")], Op::Delete).unwrap();
        assert!(after.contains("limits = { mem = 4 }"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("limits")], Op::AddChild).unwrap();
        assert!(after.contains("limits = { new_key = \"\", mem = 4 }") || after.contains("limits = { mem = 4, new_key = \"\" }"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("server"), key("port")], Op::Move(-1)).unwrap();
        assert!(after.find("port = 8080").unwrap() < after.find("hostname").unwrap(), "{after}");
        assert!(after.contains("# the port"));
        let after = do_op(&mut b, &mut s, &[key("server"), key("tags")], Op::Duplicate).unwrap();
        assert!(after.contains("tags = [\"b\"]\ntags_copy = [\"b\"]\n"), "{after}");
        // A new key goes at the top when the file has no plain keys yet.
        let mut b = buffer("[t]\nx = 1\n");
        let mut s = state(&b, Source::Toml);
        s.select_path(vec![]);
        s.run(&mut b, Op::AddChild).unwrap();
        assert_eq!(text(&b), "new_key = \"\"\n[t]\nx = 1");
    }

    #[test]
    fn toml_tables_are_renamed_deleted_and_added_by_their_headers() {
        let mut b = buffer(TOML);
        let mut s = state(&b, Source::Toml);
        // The name changes in the table's header and the headers of the tables under it.
        let after = do_op(&mut b, &mut s, &[key("server")], Op::Rename("srv".into())).unwrap();
        assert!(after.contains("[srv]\nhost") && after.contains("[srv.tls]"), "{after}");
        undo(&mut b, &mut s, Source::Toml);
        // Deleting one takes its header, its lines and the tables under it, and leaves the others alone.
        let after = do_op(&mut b, &mut s, &[key("server")], Op::Delete).unwrap();
        assert!(!after.contains("server") && !after.contains("localhost") && !after.contains("tls"), "{after}");
        assert!(after.contains("[[plugin]]\nname = \"x\"") && after.contains("# Config") && after.contains("[a]\nb.c = 1"), "{after}");
        undo(&mut b, &mut s, Source::Toml);
        // One table of an array of tables.
        let after = do_op(&mut b, &mut s, &[key("plugin"), Seg::Index(0)], Op::Delete).unwrap();
        assert!(!after.contains("name = \"x\"") && after.contains("name = \"y\""), "{after}");
        assert_eq!(after.matches("[[plugin]]").count(), 1);
        undo(&mut b, &mut s, Source::Toml);
        let after = do_op(&mut b, &mut s, &[key("plugin"), Seg::Index(0)], Op::AddAfter).unwrap();
        assert!(after.contains("name = \"x\"\n\n[[plugin]]\n\n[[plugin]]\nname = \"y\"") || after.contains("name = \"x\"\n\n[[plugin]]\n\n\n[[plugin]]"), "{after}");
        undo(&mut b, &mut s, Source::Toml);
        let after = do_op(&mut b, &mut s, &[key("server"), key("tls")], Op::AddAfter).unwrap();
        assert!(after.contains("on = true\n\n[server.new_table]"), "{after}");
        undo(&mut b, &mut s, Source::Toml);
        let after = do_op(&mut b, &mut s, &[key("server"), key("tls")], Op::AddChild).unwrap();
        assert!(after.contains("[server.tls]\nnew_key = \"\"\non = true") || after.contains("on = true\nnew_key = \"\""), "{after}");
    }

    #[test]
    fn toml_dotted_keys_and_multi_line_strings() {
        let src = "a.b = 1\na.c = 2\nx = \"\"\"\none\ntwo\"\"\"\nname = 'lit'\nd = 1979-05-27T07:32:00Z\n";
        let mut b = buffer(src);
        let mut s = state(&b, Source::Toml);
        assert!(s.editable(&b));
        s.select_path(vec![key("a")]);
        let node = s.selected_node().unwrap();
        assert_eq!(s.lock_of(node), Some(Lock::Dotted));
        assert!(do_op(&mut b, &mut s, &[key("a")], Op::Rename("z".into())).is_err());
        let after = do_op(&mut b, &mut s, &[key("a"), key("c")], Op::Rename("cc".into())).unwrap();
        assert!(after.starts_with("a.b = 1\na.cc = 2\n"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("a"), key("b")], Op::AddAfter).unwrap();
        assert!(after.starts_with("a.b = 1\na.new_key = \"\"\na.cc = 2\n"), "{after}");
        // Deleting the whole dotted table takes every line that made it.
        let after = do_op(&mut b, &mut s, &[key("a")], Op::Delete).unwrap();
        assert!(after.starts_with("x = \"\"\"\none"), "{after}");
        assert!(do_op(&mut b, &mut s, &[key("x")], Op::SetValue(K::Text, "y".into())).is_err());
        // Quote style is kept for literal strings, and a date stays a date if it is replaced by one.
        let after = do_op(&mut b, &mut s, &[key("name")], Op::SetValue(K::Text, "other".into())).unwrap();
        assert!(after.contains("name = 'other'"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("d")], Op::SetValue(K::Text, "2000-01-01".into())).unwrap();
        assert!(after.contains("d = 2000-01-01\n") || after.ends_with("d = 2000-01-01"), "{after}");
        let after = do_op(&mut b, &mut s, &[key("d")], Op::SetValue(K::Text, "soon".into())).unwrap();
        assert!(after.ends_with("d = \"soon\""), "{after}");
    }

    #[test]
    fn toml_it_cant_line_up_stays_read_only() {
        let b = buffer("a = 1\n[a]\nb = 2\n");
        assert!(!state(&b, Source::Toml).editable(&b));
        let b = buffer("a = [\n  1, # one\n  2,\n]\n[t.\"q.r\"]\nk = 'v'\n");
        assert!(state(&b, Source::Toml).editable(&b));
    }

    #[test]
    fn toml_multi_line_arrays_get_new_items_on_their_own_lines() {
        let mut b = buffer("a = [\n  1, # one\n  2,\n]\n");
        let mut s = state(&b, Source::Toml);
        let after = do_op(&mut b, &mut s, &[key("a"), Seg::Index(1)], Op::AddAfter).unwrap();
        assert_eq!(after, "a = [\n  1, # one\n  2,\n  \"\",\n]");
        let after = do_op(&mut b, &mut s, &[key("a"), Seg::Index(0)], Op::Delete).unwrap();
        assert_eq!(after, "a = [\n  2,\n  \"\",\n]");
    }
}

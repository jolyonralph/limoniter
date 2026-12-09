//! Finds where each value of a TOML file is in its text (see `src_map`): tables and their headers, arrays of tables,
//! inline tables and arrays, dotted keys, and every kind of string and bare value. The tables are built the way TOML
//! builds them (a table can be made by the headers or dotted keys under it, and keeps the place it first appeared), so
//! they line up with what the TOML reader gives. Anything it doesn't understand makes it give up, and the tree then
//! stays read-only.

use crate::json_spans::Ty;
use crate::src_map::{Info, Lock, SNode, Section, Style};

type R<T> = Result<T, ()>;

struct T {
    ty: Ty,
    kids: Vec<usize>,
    key: Option<String>,
    info: Info,
    array_of_tables: bool,
    /// Made by a dotted key.
    dotted: bool,
}

struct Scan<'a> {
    t: &'a str,
    b: &'a [u8],
    arena: Vec<T>,
}

type Seg = (String, (usize, usize));

pub fn scan(text: &str) -> Option<Vec<SNode>> {
    let mut s = Scan { t: text, b: text.as_bytes(), arena: Vec::new() };
    s.new_node(Ty::Object, None, Info { valid: true, ..Info::default() });
    s.document().ok()?;
    let mut out = Vec::new();
    s.flatten(0, &mut out, 0).ok()?;
    Some(out)
}

fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

impl Scan<'_> {
    fn len(&self) -> usize {
        self.b.len()
    }

    fn eol(&self, i: usize) -> usize {
        self.t[i..].find('\n').map_or(self.len(), |p| i + p)
    }

    fn skip_ws(&self, mut i: usize) -> usize {
        while i < self.len() && is_ws(self.b[i]) {
            i += 1;
        }
        i
    }

    /// The next thing that isn't a space, a line ending or a comment.
    fn skip_blank(&self, mut i: usize) -> usize {
        loop {
            while i < self.len() && (is_ws(self.b[i]) || self.b[i] == b'\n' || self.b[i] == b'\r') {
                i += 1;
            }
            if i < self.len() && self.b[i] == b'#' {
                i = self.eol(i);
            } else {
                return i;
            }
        }
    }

    fn new_node(&mut self, ty: Ty, key: Option<String>, info: Info) -> usize {
        self.arena.push(T { ty, kids: Vec::new(), key, info, array_of_tables: false, dotted: false });
        self.arena.len() - 1
    }

    fn find(&self, parent: usize, name: &str) -> Option<usize> {
        self.arena[parent].kids.iter().copied().find(|k| self.arena[*k].key.as_deref() == Some(name))
    }

    fn document(&mut self) -> R<()> {
        let mut cur = 0usize;
        let mut i = self.skip_blank(0);
        while i < self.len() {
            let start = i;
            let end;
            if self.b[i] == b'[' {
                let (section_owner, header_end) = self.header(i)?;
                cur = section_owner;
                end = header_end;
            } else {
                end = self.key_value(i, cur, false)?;
                if let Some(section) = &mut self.arena[cur].info.section {
                    section.body_end = section.body_end.max(end);
                }
            }
            let _ = start;
            let rest = self.skip_ws(end);
            if rest < self.len() && self.b[rest] != b'\n' && self.b[rest] != b'\r' && self.b[rest] != b'#' {
                return Err(());
            }
            i = self.skip_blank(rest);
        }
        Ok(())
    }

    // ----- Keys -----

    /// A dotted key's names, each with where it is, and the end of the key.
    fn dotted_key(&self, mut p: usize) -> R<(Vec<Seg>, usize)> {
        let mut segs = Vec::new();
        loop {
            p = self.skip_ws(p);
            let (name, e) = self.one_key(p)?;
            segs.push((name, (p, e)));
            let q = self.skip_ws(e);
            if q < self.len() && self.b[q] == b'.' {
                p = q + 1;
            } else {
                return Ok((segs, q));
            }
        }
    }

    fn one_key(&self, p: usize) -> R<(String, usize)> {
        if p >= self.len() {
            return Err(());
        }
        match self.b[p] {
            b'"' => {
                let e = self.basic_end(p)?;
                Ok((decode_basic(&self.t[p + 1..e - 1]), e))
            }
            b'\'' => {
                let close = self.t[p + 1..].find(['\'', '\n']).ok_or(())? + p + 1;
                if self.b[close] != b'\'' {
                    return Err(());
                }
                Ok((self.t[p + 1..close].to_string(), close + 1))
            }
            _ => {
                let mut e = p;
                while e < self.len() && (self.b[e].is_ascii_alphanumeric() || self.b[e] == b'_' || self.b[e] == b'-') {
                    e += 1;
                }
                if e == p { Err(()) } else { Ok((self.t[p..e].to_string(), e)) }
            }
        }
    }

    /// The end of a `"..."` string on one line.
    fn basic_end(&self, i: usize) -> R<usize> {
        let mut p = i + 1;
        while p < self.len() {
            match self.b[p] {
                b'\\' => p += 2,
                b'"' => return Ok(p + 1),
                b'\n' => return Err(()),
                _ => p += 1,
            }
        }
        Err(())
    }

    // ----- Headers -----

    /// A `[table]` or `[[table]]` line: the table it starts, and where the header ends.
    fn header(&mut self, i: usize) -> R<(usize, usize)> {
        let array = self.t[i..].starts_with("[[");
        let (segs, after) = self.dotted_key(i + if array { 2 } else { 1 })?;
        let close = if array { "]]" } else { "]" };
        if !self.t[after..].starts_with(close) {
            return Err(());
        }
        let header_end = after + close.len();
        let mut at = 0;
        let last = segs.len() - 1;
        for (name, span) in &segs[..last] {
            let child = match self.find(at, name) {
                Some(c) => c,
                None => self.make_implied(at, name, *span, false),
            };
            at = self.enter(child)?;
        }
        let (name, span) = &segs[last];
        let section = Section { header: (i, header_end), segs: segs.iter().map(|s| s.1).collect(), body_end: header_end, array_item: array };
        let info = Info { valid: true, key: None, value: (i, header_end), entry: (i, header_end), section: Some(section), ..Info::default() };
        if array {
            let list = match self.find(at, name) {
                Some(c) if self.arena[c].array_of_tables => c,
                Some(_) => return Err(()),
                None => {
                    let c = self.new_node(Ty::Array, Some(name.clone()), Info { valid: true, key: Some(*span), value: *span, entry: *span, implied: true, ..Info::default() });
                    self.arena[c].array_of_tables = true;
                    self.arena[at].kids.push(c);
                    c
                }
            };
            let element = self.new_node(Ty::Object, None, info);
            self.arena[list].kids.push(element);
            return Ok((element, header_end));
        }
        match self.find(at, name) {
            None => {
                let mut info = info;
                info.key = Some(*span);
                let c = self.new_node(Ty::Object, Some(name.clone()), info);
                self.arena[at].kids.push(c);
                Ok((c, header_end))
            }
            Some(c) => {
                let node = &mut self.arena[c];
                // Only a table that exists because of the tables under it may be written out now.
                if node.ty != Ty::Object || node.dotted || node.info.section.is_some() || !node.info.implied {
                    return Err(());
                }
                node.info.section = info.section;
                node.info.implied = false;
                node.info.key = Some(*span);
                node.info.entry = info.entry;
                node.info.value = info.value;
                Ok((c, header_end))
            }
        }
    }

    fn make_implied(&mut self, parent: usize, name: &str, span: (usize, usize), dotted: bool) -> usize {
        let lock = dotted.then_some(Lock::Dotted);
        let c = self.new_node(Ty::Object, Some(name.to_string()), Info { valid: true, key: Some(span), value: span, entry: span, implied: true, lock, ..Info::default() });
        self.arena[c].dotted = dotted;
        self.arena[parent].kids.push(c);
        c
    }

    /// The table to go into for the next name of a header: itself, or the last table of a list of tables.
    fn enter(&self, node: usize) -> R<usize> {
        match self.arena[node].ty {
            Ty::Object => Ok(node),
            Ty::Array if self.arena[node].array_of_tables => self.arena[node].kids.last().copied().ok_or(()),
            _ => Err(()),
        }
    }

    // ----- Keys and values -----

    /// A `key = value` line (or inline table member) into the table `table`. Gives the end of the value.
    fn key_value(&mut self, i: usize, table: usize, inside_flow: bool) -> R<usize> {
        let (segs, after) = self.dotted_key(i)?;
        let eq = self.skip_ws(after);
        if eq >= self.len() || self.b[eq] != b'=' {
            return Err(());
        }
        let v = self.skip_ws(eq + 1);
        let (node, end) = self.value(v)?;
        let mut at = table;
        let last = segs.len() - 1;
        for (name, span) in &segs[..last] {
            at = match self.find(at, name) {
                Some(c) => {
                    let n = &self.arena[c];
                    if n.ty != Ty::Object || n.info.section.is_some() || (!n.dotted && !n.info.implied) {
                        return Err(());
                    }
                    c
                }
                None => {
                    let c = self.make_implied(at, name, *span, true);
                    self.arena[c].info.flow = inside_flow;
                    c
                }
            };
        }
        let (name, span) = &segs[last];
        if self.find(at, name).is_some() {
            return Err(());
        }
        let n = &mut self.arena[node];
        n.key = Some(name.clone());
        n.info.key = Some(*span);
        n.info.entry = (i, end);
        n.info.flow = inside_flow;
        self.arena[at].kids.push(node);
        Ok(end)
    }

    /// A value at this byte: the node made for it and where it ends.
    fn value(&mut self, p: usize) -> R<(usize, usize)> {
        if p >= self.len() {
            return Err(());
        }
        let base = |value: (usize, usize), style: Style, lock: Option<Lock>| Info { valid: true, value, entry: value, style, lock, ..Info::default() };
        match self.b[p] {
            b'"' if self.t[p..].starts_with("\"\"\"") => {
                let e = self.multi_end(p, "\"\"\"", true)?;
                Ok((self.new_node(Ty::String, None, base((p, e), Style::Double, Some(Lock::MultiLine))), e))
            }
            b'\'' if self.t[p..].starts_with("'''") => {
                let e = self.multi_end(p, "'''", false)?;
                Ok((self.new_node(Ty::String, None, base((p, e), Style::Single, Some(Lock::MultiLine))), e))
            }
            b'"' => {
                let e = self.basic_end(p)?;
                Ok((self.new_node(Ty::String, None, base((p, e), Style::Double, None)), e))
            }
            b'\'' => {
                let close = self.t[p + 1..].find(['\'', '\n']).ok_or(())? + p + 1;
                if self.b[close] != b'\'' {
                    return Err(());
                }
                Ok((self.new_node(Ty::String, None, base((p, close + 1), Style::Single, None)), close + 1))
            }
            b'[' => {
                let node = self.new_node(Ty::Array, None, Info { valid: true, ..Info::default() });
                let mut q = self.skip_blank(p + 1);
                loop {
                    if q >= self.len() {
                        return Err(());
                    }
                    if self.b[q] == b']' {
                        break;
                    }
                    let (child, end) = self.value(q)?;
                    let c = &mut self.arena[child];
                    c.info.flow = true;
                    c.info.entry = (q, end);
                    self.arena[node].kids.push(child);
                    q = self.skip_blank(end);
                    if q < self.len() && self.b[q] == b',' {
                        q = self.skip_blank(q + 1);
                    } else if q >= self.len() || self.b[q] != b']' {
                        return Err(());
                    }
                }
                self.arena[node].info.value = (p, q + 1);
                self.arena[node].info.entry = (p, q + 1);
                Ok((node, q + 1))
            }
            b'{' => {
                let node = self.new_node(Ty::Object, None, Info { valid: true, ..Info::default() });
                let mut q = self.skip_blank(p + 1);
                loop {
                    if q >= self.len() {
                        return Err(());
                    }
                    if self.b[q] == b'}' {
                        break;
                    }
                    let end = self.key_value(q, node, true)?;
                    q = self.skip_blank(end);
                    if q < self.len() && self.b[q] == b',' {
                        q = self.skip_blank(q + 1);
                    } else if q >= self.len() || self.b[q] != b'}' {
                        return Err(());
                    }
                }
                self.arena[node].info.value = (p, q + 1);
                self.arena[node].info.entry = (p, q + 1);
                Ok((node, q + 1))
            }
            _ => {
                let mut e = p;
                while e < self.len() && !matches!(self.b[e], b',' | b']' | b'}' | b'#' | b'\n' | b'\r') && !is_ws(self.b[e]) {
                    e += 1;
                }
                // A date and a time may be apart by a space.
                let token = &self.t[p..e];
                if token.len() == 10 && token.as_bytes()[4] == b'-' && self.b.get(e) == Some(&b' ') && self.b.get(e + 1).is_some_and(u8::is_ascii_digit) {
                    e += 1;
                    while e < self.len() && !matches!(self.b[e], b',' | b']' | b'}' | b'#' | b'\n' | b'\r') && !is_ws(self.b[e]) {
                        e += 1;
                    }
                }
                if e == p {
                    return Err(());
                }
                Ok((self.new_node(Ty::String, None, base((p, e), Style::Plain, None)), e))
            }
        }
    }

    /// The end of a multi-line string that starts with three quotes at `p`.
    fn multi_end(&self, p: usize, quote: &str, escapes: bool) -> R<usize> {
        let mut q = p + 3;
        while q < self.len() {
            if escapes && self.b[q] == b'\\' {
                q += 2;
            } else if self.t[q..].starts_with(quote) {
                // Up to two more quotes may belong to the text.
                let mut e = q + 3;
                while e < self.len() && e < q + 5 && self.b[e] == quote.as_bytes()[0] {
                    e += 1;
                }
                return Ok(e);
            } else {
                q += 1;
            }
        }
        Err(())
    }

    fn flatten(&self, node: usize, out: &mut Vec<SNode>, depth: usize) -> R<()> {
        if depth > 400 {
            return Err(());
        }
        let n = &self.arena[node];
        let at = out.len();
        out.push(SNode { ty: n.ty, alias: false, children: n.kids.len() as u32, end: 0, key_text: n.key.clone(), info: n.info.clone() });
        for &k in &n.kids {
            self.flatten(k, out, depth + 1)?;
        }
        out[at].end = out.len() as u32;
        Ok(())
    }
}

/// A basic string's text: the escapes TOML shares with JSON, and `\U` with eight digits.
fn decode_basic(inner: &str) -> String {
    crate::json_spans::unescape(&format!("\"{inner}\""))
}

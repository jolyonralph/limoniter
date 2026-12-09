//! Finds where each value of a YAML file is in its text (see `src_map`). It understands block and flow mappings and
//! sequences, plain and quoted scalars, block scalars, anchors, tags and aliases, comments and one document. Anything
//! else (several documents, `? ` keys, multi-line plain text in flow collections) makes it give up, and the tree
//! then stays read-only.

use crate::json_spans::Ty;
use crate::src_map::{Info, Lock, SNode, Style};

type R<T> = Result<T, ()>;

struct Scan<'a> {
    t: &'a str,
    b: &'a [u8],
    nodes: Vec<SNode>,
}

/// What a value hangs from: where its member starts and what leads into it.
struct Head {
    key: Option<((usize, usize), String)>,
    entry: usize,
    lead_end: usize,
    flow: bool,
}

pub fn scan(text: &str) -> Option<Vec<SNode>> {
    let mut s = Scan { t: text, b: text.as_bytes(), nodes: Vec::new() };
    s.document().ok()?;
    Some(s.nodes)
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

    fn col(&self, i: usize) -> usize {
        let ls = self.t[..i].rfind('\n').map_or(0, |p| p + 1);
        self.t[ls..i].chars().count()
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

    /// Whether a space, a line ending or the end of the text is at this byte.
    fn sep(&self, i: usize) -> bool {
        i >= self.len() || is_ws(self.b[i]) || self.b[i] == b'\n' || self.b[i] == b'\r'
    }

    fn doc_marker(&self, i: usize) -> bool {
        (self.t[i..].starts_with("---") || self.t[i..].starts_with("...")) && self.col(i) == 0 && self.sep(i + 3)
    }

    fn quiet(&self, i: usize) -> bool {
        i >= self.len() || self.b[i] == b'\n' || self.b[i] == b'\r' || self.b[i] == b'#'
    }

    fn document(&mut self) -> R<()> {
        let mut i = self.skip_blank(0);
        while i < self.len() && self.b[i] == b'%' {
            i = self.skip_blank(self.eol(i));
        }
        if self.t[i..].starts_with("---") && self.sep(i + 3) {
            i = self.skip_ws(i + 3);
            if self.quiet(i) {
                i = self.skip_blank(i);
            }
        }
        let head = Head { key: None, entry: i, lead_end: i, flow: false };
        let end = if i >= self.len() || self.doc_marker(i) { self.empty_scalar(head, None) } else { self.node(i, -1, head, true)? };
        let k = self.skip_blank(end);
        if k < self.len() {
            // Only a document end may follow, and then nothing.
            if !(self.t[k..].starts_with("...") && self.sep(k + 3) && self.skip_blank(k + 3) >= self.len()) {
                return Err(());
            }
        }
        Ok(())
    }

    fn push(&mut self, ty: Ty, head: &Head, lock: Option<Lock>) -> usize {
        self.nodes.push(SNode {
            ty,
            alias: false,
            children: 0,
            end: 0,
            key_text: head.key.as_ref().map(|k| k.1.clone()),
            info: Info { valid: true, key: head.key.as_ref().map(|k| k.0), entry: (head.entry, head.entry), lead_end: head.lead_end, lock, flow: head.flow, ..Info::default() },
        });
        self.nodes.len() - 1
    }

    fn close(&mut self, idx: usize, kids: u32, value: (usize, usize)) {
        let n = &mut self.nodes[idx];
        n.children = kids;
        n.end = 0;
        n.info.value = value;
        n.info.entry.1 = value.1;
        let end = self.nodes.len() as u32;
        self.nodes[idx].end = end;
    }

    fn scalar(&mut self, head: &Head, value: (usize, usize), style: Style, lock: Option<Lock>) -> usize {
        let idx = self.push(Ty::String, head, lock);
        self.nodes[idx].info.style = style;
        self.close(idx, 0, value);
        value.1
    }

    fn empty_scalar(&mut self, head: Head, lock: Option<Lock>) -> usize {
        let at = head.lead_end;
        let idx = self.push(Ty::Null, &head, lock);
        self.nodes[idx].info.empty = true;
        self.close(idx, 0, (at, at));
        at
    }

    fn style_at(&self, i: usize) -> Style {
        match self.b[i] {
            b'"' => Style::Double,
            b'\'' => Style::Single,
            _ => Style::Plain,
        }
    }

    /// One value that starts at this byte, whose parent is indented `pindent`. Gives the end of what it takes up.
    /// `blocks` says whether a block mapping or sequence may start here (it may not, right after `key:`).
    fn node(&mut self, i0: usize, pindent: i64, head: Head, mut blocks: bool) -> R<usize> {
        let mut i = i0;
        let mut lock = None;
        while i < self.len() && (self.b[i] == b'&' || self.b[i] == b'!') {
            lock = Some(if self.b[i] == b'&' { Lock::Anchor } else { lock.unwrap_or(Lock::Tag) });
            while i < self.len() && !self.sep(i) {
                i += 1;
            }
            let j = self.skip_ws(i);
            if self.quiet(j) {
                // The value is on the lines below, if it is indented more.
                let k = self.skip_blank(j);
                if k < self.len() && (self.col(k) as i64) > pindent && !self.doc_marker(k) {
                    i = k;
                    blocks = true;
                } else {
                    return Ok(self.empty_scalar(head, lock));
                }
            } else {
                i = j;
            }
        }
        if i >= self.len() || self.quiet(i) {
            return Ok(self.empty_scalar(head, lock));
        }
        let c = self.b[i];
        if c == b'-' && self.sep(i + 1) {
            return if blocks { self.block_seq(i, head, lock) } else { Err(()) };
        }
        match c {
            b'[' | b'{' => self.flow_collection(i, head, lock),
            b'|' | b'>' => self.block_scalar(i, pindent, head, lock),
            b'*' => {
                let mut e = i;
                while !self.sep(e) {
                    e += 1;
                }
                let end = self.scalar(&head, (i, e), Style::Plain, Some(Lock::Alias));
                let last = self.nodes.len() - 1;
                self.nodes[last].alias = true;
                Ok(end)
            }
            b'"' | b'\'' => {
                let e = self.quoted_end(i)?;
                let j = self.skip_ws(e);
                if j < self.len() && self.b[j] == b':' && self.sep(j + 1) && !self.t[i..e].contains('\n') {
                    return if blocks { self.block_map(i, head, lock) } else { Err(()) };
                }
                let lock = lock.or_else(|| self.t[i..e].contains('\n').then_some(Lock::MultiLine));
                Ok(self.scalar(&head, (i, e), self.style_at(i), lock))
            }
            _ => {
                if self.find_key_colon(i).is_some() {
                    return if blocks { self.block_map(i, head, lock) } else { Err(()) };
                }
                self.plain(i, pindent, head, lock)
            }
        }
    }

    /// A colon on this line that makes what is before it a key.
    fn find_key_colon(&self, i: usize) -> Option<usize> {
        let end = self.eol(i);
        let mut p = i;
        while p < end {
            if self.b[p] == b':' && self.sep(p + 1) {
                return Some(p);
            }
            if self.b[p] == b'#' && p > i && is_ws(self.b[p - 1]) {
                return None;
            }
            p += 1;
        }
        None
    }

    /// The end of the text on this line before any comment, without the spaces at its end.
    fn trimmed_line_end(&self, from: usize) -> usize {
        let end = self.eol(from);
        let mut e = from;
        let mut p = from;
        while p < end {
            if self.b[p] == b'#' && p > from && is_ws(self.b[p - 1]) {
                break;
            }
            if !is_ws(self.b[p]) && self.b[p] != b'\r' {
                e = p + 1;
            }
            p += 1;
        }
        e
    }

    fn plain(&mut self, i: usize, pindent: i64, head: Head, lock: Option<Lock>) -> R<usize> {
        let mut end = self.trimmed_line_end(i);
        let mut multi = false;
        let mut pos = self.eol(end);
        while pos < self.len() {
            let p = self.skip_ws(pos + 1);
            if p >= self.len() {
                break;
            }
            if self.b[p] == b'\n' || self.b[p] == b'\r' {
                pos = p;
                continue;
            }
            if self.b[p] == b'#' || (self.col(p) as i64) <= pindent || self.doc_marker(p) {
                break;
            }
            if self.find_key_colon(p).is_some() {
                return Err(());
            }
            multi = true;
            end = self.trimmed_line_end(p);
            pos = self.eol(end);
        }
        let lock = lock.or(multi.then_some(Lock::MultiLine));
        Ok(self.scalar(&head, (i, end), Style::Plain, lock))
    }

    fn block_scalar(&mut self, i: usize, pindent: i64, head: Head, lock: Option<Lock>) -> R<usize> {
        let mut end = self.trimmed_line_end(i);
        let mut pos = self.eol(i);
        while pos < self.len() {
            let p = self.skip_ws(pos + 1);
            if p >= self.len() {
                break;
            }
            if self.b[p] == b'\n' || self.b[p] == b'\r' {
                pos = p;
                continue;
            }
            if (self.col(p) as i64) <= pindent || self.doc_marker(p) {
                break;
            }
            end = self.eol(p);
            // A carriage return belongs to the line ending.
            if end > p && self.b[end - 1] == b'\r' {
                end -= 1;
            }
            pos = end;
        }
        Ok(self.scalar(&head, (i, end), Style::Plain, lock.or(Some(Lock::Block))))
    }

    fn quoted_end(&self, i: usize) -> R<usize> {
        let q = self.b[i];
        let mut p = i + 1;
        while p < self.len() {
            match self.b[p] {
                b'\\' if q == b'"' => p += 2,
                c if c == q => {
                    if q == b'\'' && self.b.get(p + 1) == Some(&b'\'') {
                        p += 2;
                    } else {
                        return Ok(p + 1);
                    }
                }
                _ => p += 1,
            }
        }
        Err(())
    }

    fn decode_quoted(&self, span: (usize, usize)) -> String {
        let quoted = &self.t[span.0..span.1];
        if self.b[span.0] == b'"' { crate::json_spans::unescape(quoted) } else { quoted[1..quoted.len() - 1].replace("''", "'") }
    }

    /// The key at the start of a block mapping's member: its span and text, and where its colon is.
    fn block_key(&self, p: usize) -> R<((usize, usize), String, usize)> {
        if p >= self.len() {
            return Err(());
        }
        match self.b[p] {
            b'"' | b'\'' => {
                let e = self.quoted_end(p)?;
                let j = self.skip_ws(e);
                if self.t[p..e].contains('\n') || j >= self.len() || self.b[j] != b':' || !self.sep(j + 1) {
                    return Err(());
                }
                Ok(((p, e), self.decode_quoted((p, e)), j))
            }
            b'?' | b'&' | b'*' | b'!' | b'|' | b'>' | b'%' | b'@' | b'`' | b'[' | b'{' | b'#' => Err(()),
            _ => {
                let colon = self.find_key_colon(p).ok_or(())?;
                let mut e = colon;
                while e > p && is_ws(self.b[e - 1]) {
                    e -= 1;
                }
                if e == p {
                    return Err(());
                }
                Ok(((p, e), self.t[p..e].to_string(), colon))
            }
        }
    }

    fn block_seq(&mut self, i: usize, head: Head, lock: Option<Lock>) -> R<usize> {
        let c = self.col(i);
        let idx = self.push(Ty::Array, &head, lock);
        let mut kids = 0;
        let mut p = i;
        let last_end;
        loop {
            let item = Head { key: None, entry: p, lead_end: p + 1, flow: false };
            let j = self.skip_ws(p + 1);
            let end = if self.quiet(j) {
                let k = self.skip_blank(j);
                if k < self.len() && self.col(k) > c && !self.doc_marker(k) { self.node(k, c as i64, item, true)? } else { self.empty_scalar(item, None) }
            } else {
                self.node(j, c as i64, item, true)?
            };
            kids += 1;
            let k = self.skip_blank(end);
            if k >= self.len() || self.doc_marker(k) {
                last_end = end;
                break;
            }
            if !self.t[end..k].contains('\n') {
                return Err(());
            }
            if self.col(k) == c && self.b[k] == b'-' && self.sep(k + 1) {
                p = k;
                continue;
            }
            if self.col(k) > c {
                return Err(());
            }
            last_end = end;
            break;
        }
        self.close(idx, kids, (i, last_end));
        Ok(last_end)
    }

    fn block_map(&mut self, i: usize, head: Head, lock: Option<Lock>) -> R<usize> {
        let c = self.col(i);
        let idx = self.push(Ty::Object, &head, lock);
        let mut kids = 0;
        let mut p = i;
        let last_end;
        loop {
            let (span, text, colon) = self.block_key(p)?;
            let lead_end = colon + 1;
            let member = Head { key: Some((span, text)), entry: p, lead_end, flow: false };
            let j = self.skip_ws(lead_end);
            let end = if self.quiet(j) {
                let k = self.skip_blank(j);
                let deeper = k < self.len() && !self.doc_marker(k) && (self.col(k) > c || (self.col(k) == c && self.b[k] == b'-' && self.sep(k + 1)));
                if deeper { self.node(k, c as i64, member, true)? } else { self.empty_scalar(member, None) }
            } else {
                self.node(j, c as i64, member, false)?
            };
            kids += 1;
            let k = self.skip_blank(end);
            if k >= self.len() || self.doc_marker(k) {
                last_end = end;
                break;
            }
            if !self.t[end..k].contains('\n') {
                return Err(());
            }
            let kc = self.col(k);
            if kc == c && !(self.b[k] == b'-' && self.sep(k + 1)) {
                p = k;
                continue;
            }
            if kc > c {
                return Err(());
            }
            last_end = end;
            break;
        }
        self.close(idx, kids, (i, last_end));
        Ok(last_end)
    }

    fn flow_collection(&mut self, i: usize, head: Head, lock: Option<Lock>) -> R<usize> {
        let open = self.b[i];
        let close = if open == b'[' { b']' } else { b'}' };
        let idx = self.push(if open == b'[' { Ty::Array } else { Ty::Object }, &head, lock);
        let mut kids = 0;
        let mut p = self.skip_blank(i + 1);
        loop {
            if p >= self.len() {
                return Err(());
            }
            if self.b[p] == close {
                break;
            }
            let entry = p;
            let end = if open == b'{' {
                let (span, text, colon) = self.flow_key(p)?;
                let lead_end = colon + 1;
                let member = Head { key: Some((span, text)), entry, lead_end, flow: true };
                let q = self.skip_blank(lead_end);
                if q >= self.len() {
                    return Err(());
                }
                if self.b[q] == b',' || self.b[q] == b'}' { self.empty_scalar(member, None) } else { self.flow_node(q, member)? }
            } else {
                let member = Head { key: None, entry, lead_end: p, flow: true };
                self.flow_node(p, member)?
            };
            kids += 1;
            p = self.skip_blank(end);
            if p >= self.len() {
                return Err(());
            }
            if self.b[p] == b',' {
                p = self.skip_blank(p + 1);
            } else if self.b[p] != close {
                return Err(());
            }
        }
        self.close(idx, kids, (i, p + 1));
        Ok(p + 1)
    }

    fn flow_key(&self, p: usize) -> R<((usize, usize), String, usize)> {
        match self.b[p] {
            b'"' | b'\'' => {
                let e = self.quoted_end(p)?;
                let j = self.skip_ws(e);
                if j >= self.len() || self.b[j] != b':' {
                    return Err(());
                }
                Ok(((p, e), self.decode_quoted((p, e)), j))
            }
            b'[' | b'{' | b'&' | b'*' | b'!' | b'?' | b'|' | b'>' => Err(()),
            _ => {
                let mut q = p;
                while q < self.len() {
                    match self.b[q] {
                        b':' if self.sep(q + 1) || matches!(self.b.get(q + 1), Some(b',' | b'}' | b']')) => {
                            let mut e = q;
                            while e > p && is_ws(self.b[e - 1]) {
                                e -= 1;
                            }
                            return if e == p { Err(()) } else { Ok(((p, e), self.t[p..e].to_string(), q)) };
                        }
                        b',' | b'}' | b']' | b'\n' => return Err(()),
                        _ => q += 1,
                    }
                }
                Err(())
            }
        }
    }

    fn flow_node(&mut self, q: usize, head: Head) -> R<usize> {
        match self.b[q] {
            b'[' | b'{' => self.flow_collection(q, head, None),
            b'"' | b'\'' => {
                let e = self.quoted_end(q)?;
                let lock = self.t[q..e].contains('\n').then_some(Lock::MultiLine);
                Ok(self.scalar(&head, (q, e), self.style_at(q), lock))
            }
            b'*' => {
                let mut e = q;
                while !self.sep(e) && !matches!(self.b[e], b',' | b']' | b'}') {
                    e += 1;
                }
                let end = self.scalar(&head, (q, e), Style::Plain, Some(Lock::Alias));
                let last = self.nodes.len() - 1;
                self.nodes[last].alias = true;
                Ok(end)
            }
            b'&' | b'!' | b'?' | b'|' | b'>' => Err(()),
            _ => {
                let mut e = q;
                while e < self.len() {
                    match self.b[e] {
                        b',' | b']' | b'}' => break,
                        b'\n' => return Err(()),
                        b':' if self.sep(e + 1) => return Err(()),
                        b'#' if e > q && is_ws(self.b[e - 1]) => break,
                        _ => e += 1,
                    }
                }
                while e > q && is_ws(self.b[e - 1]) {
                    e -= 1;
                }
                if e == q {
                    return Err(());
                }
                Ok(self.scalar(&head, (q, e), Style::Plain, None))
            }
        }
    }
}

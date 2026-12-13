//! A small PDF reader, made for scanned magazine pages: it finds the pages, and draws their pictures into a
//! raster at the dpi asked for. Text, lines and fonts are not drawn. It is separate from `pdf.rs`, which writes PDFs.
//!
//! Read-only and forgiving: broken cross-reference tables are rebuilt by looking for the objects themselves, and
//! anything it can't make sense of is an error message, never a panic or a hang. Nothing but the cross-references
//! and the page tree is read when a file is opened, so a big scan opens at once; a page is decoded only when asked.
#![allow(dead_code)] // The Paper tab, built on this, comes next.

use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use crate::i18n::tr;

type Dict = HashMap<String, Obj>;

/// The most a single decoded stream may grow to, so a small file can't ask for the whole memory.
const MAX_DECODED: usize = 768 << 20;
/// The most pixels a single picture or page may have.
const MAX_PIXELS: usize = 400 << 20;

// ---------------------------------------------------------------- objects

#[derive(Clone, Debug)]
enum Obj {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Str(Vec<u8>),
    Name(String),
    Arr(Vec<Obj>),
    Dict(Dict),
    Stream(Box<Stream>),
    Ref(u32, u16),
}

/// A stream: its dictionary, and where its raw bytes lie in the file.
#[derive(Clone, Debug)]
struct Stream {
    dict: Dict,
    start: usize,
    len: usize,
}

impl Obj {
    fn num(&self) -> Option<f64> {
        match self {
            Obj::Int(i) => Some(*i as f64),
            Obj::Real(r) => Some(*r),
            _ => None,
        }
    }
    fn int(&self) -> Option<i64> {
        match self {
            Obj::Int(i) => Some(*i),
            Obj::Real(r) if r.is_finite() => Some(*r as i64),
            _ => None,
        }
    }
    fn name(&self) -> Option<&str> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }
    fn dict(&self) -> Option<&Dict> {
        match self {
            Obj::Dict(d) => Some(d),
            Obj::Stream(s) => Some(&s.dict),
            _ => None,
        }
    }
    fn arr(&self) -> Option<&Vec<Obj>> {
        match self {
            Obj::Arr(a) => Some(a),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- reading tokens

fn is_ws(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

enum Tok {
    Obj(Obj),
    ArrOpen,
    ArrClose,
    DictOpen,
    DictClose,
    Kw(Vec<u8>),
    Eof,
}

/// What `value` reads: an object, a keyword (an operator in a content stream), or the end of an array or dictionary.
enum Val {
    Obj(Obj),
    Kw(Vec<u8>),
    Close,
    Eof,
}

struct Lexer<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(d: &'a [u8], pos: usize) -> Lexer<'a> {
        Lexer { d, pos }
    }

    fn peek(&self) -> Option<u8> {
        self.d.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if is_ws(b) {
                self.pos += 1;
            } else if b == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn starts_with(&self, s: &[u8]) -> bool {
        self.d.get(self.pos..).is_some_and(|r| r.starts_with(s))
    }

    fn tok(&mut self) -> Tok {
        loop {
            self.skip_ws();
            let Some(b) = self.peek() else { return Tok::Eof };
            match b {
                b'/' => {
                    self.pos += 1;
                    return Tok::Obj(Obj::Name(self.name()));
                }
                b'(' => {
                    self.pos += 1;
                    return Tok::Obj(Obj::Str(self.literal()));
                }
                b'<' => {
                    if self.d.get(self.pos + 1) == Some(&b'<') {
                        self.pos += 2;
                        return Tok::DictOpen;
                    }
                    self.pos += 1;
                    return Tok::Obj(Obj::Str(self.hex()));
                }
                b'>' => {
                    if self.d.get(self.pos + 1) == Some(&b'>') {
                        self.pos += 2;
                        return Tok::DictClose;
                    }
                    self.pos += 1;
                }
                b'[' => {
                    self.pos += 1;
                    return Tok::ArrOpen;
                }
                b']' => {
                    self.pos += 1;
                    return Tok::ArrClose;
                }
                b'{' | b'}' => {
                    self.pos += 1;
                    return Tok::Kw(vec![b]);
                }
                b')' => self.pos += 1,
                _ => {
                    let start = self.pos;
                    while let Some(c) = self.peek() {
                        if is_ws(c) || is_delim(c) {
                            break;
                        }
                        self.pos += 1;
                    }
                    let word = &self.d[start..self.pos];
                    if let Some(n) = parse_number(word) {
                        return Tok::Obj(n);
                    }
                    return match word {
                        b"true" => Tok::Obj(Obj::Bool(true)),
                        b"false" => Tok::Obj(Obj::Bool(false)),
                        b"null" => Tok::Obj(Obj::Null),
                        _ => Tok::Kw(word.to_vec()),
                    };
                }
            }
        }
    }

    fn name(&mut self) -> String {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            if is_ws(c) || is_delim(c) {
                break;
            }
            self.pos += 1;
            if c == b'#' {
                let hi = self.d.get(self.pos).and_then(|&h| (h as char).to_digit(16));
                let lo = self.d.get(self.pos + 1).and_then(|&h| (h as char).to_digit(16));
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push((h * 16 + l) as u8);
                    self.pos += 2;
                    continue;
                }
            }
            out.push(c);
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut depth = 1;
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\\' => {
                    let Some(e) = self.peek() else { break };
                    self.pos += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = u32::from(e - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(o @ b'0'..=b'7') => {
                                        v = v * 8 + u32::from(o - b'0');
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut half: Option<u8> = None;
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == b'>' {
                break;
            }
            if let Some(v) = (c as char).to_digit(16) {
                match half.take() {
                    Some(h) => out.push(h * 16 + v as u8),
                    None => half = Some(v as u8),
                }
            }
        }
        if let Some(h) = half {
            out.push(h * 16);
        }
        out
    }

    /// Reads one object, or a keyword. With `refs`, "12 0 R" is read as a reference.
    fn value(&mut self, depth: u32, refs: bool) -> Val {
        if depth > 48 {
            return Val::Eof;
        }
        match self.tok() {
            Tok::Eof => Val::Eof,
            Tok::Kw(k) => Val::Kw(k),
            Tok::ArrClose | Tok::DictClose => Val::Close,
            Tok::Obj(Obj::Int(n)) => {
                if refs && (0..=u32::MAX as i64).contains(&n) {
                    let save = self.pos;
                    if let Tok::Obj(Obj::Int(g)) = self.tok()
                        && let Tok::Kw(k) = self.tok()
                        && k == b"R"
                        && (0..=65535).contains(&g)
                    {
                        return Val::Obj(Obj::Ref(n as u32, g as u16));
                    }
                    self.pos = save;
                }
                Val::Obj(Obj::Int(n))
            }
            Tok::Obj(o) => Val::Obj(o),
            Tok::ArrOpen => {
                let mut items = Vec::new();
                loop {
                    match self.value(depth + 1, refs) {
                        Val::Obj(o) => items.push(o),
                        Val::Kw(_) => {}
                        Val::Close | Val::Eof => break,
                    }
                    if items.len() > 4_000_000 {
                        break;
                    }
                }
                Val::Obj(Obj::Arr(items))
            }
            Tok::DictOpen => {
                let mut dict = Dict::new();
                loop {
                    let key = match self.value(depth + 1, refs) {
                        Val::Obj(Obj::Name(k)) => k,
                        Val::Close | Val::Eof => break,
                        _ => continue,
                    };
                    match self.value(depth + 1, refs) {
                        Val::Obj(o) => {
                            dict.insert(key, o);
                        }
                        Val::Kw(_) => {}
                        Val::Close | Val::Eof => break,
                    }
                }
                Val::Obj(Obj::Dict(dict))
            }
        }
    }
}

/// A number as PDF writes it, a little leniently ("+3", "-.5", "4.").
fn parse_number(w: &[u8]) -> Option<Obj> {
    let mut i = 0;
    let mut neg = false;
    while i < w.len() && (w[i] == b'+' || w[i] == b'-') {
        neg |= w[i] == b'-';
        i += 1;
    }
    let digits_start = i;
    let mut int: i64 = 0;
    let mut overflow = false;
    while i < w.len() && w[i].is_ascii_digit() {
        match int.checked_mul(10).and_then(|v| v.checked_add(i64::from(w[i] - b'0'))) {
            Some(v) => int = v,
            None => overflow = true,
        }
        i += 1;
    }
    let int_digits = i - digits_start;
    if i == w.len() {
        if int_digits == 0 {
            return None;
        }
        if overflow {
            return Some(Obj::Real(if neg { -1e18 } else { 1e18 }));
        }
        return Some(Obj::Int(if neg { -int } else { int }));
    }
    if w[i] != b'.' {
        return None;
    }
    i += 1;
    let mut frac = 0.0f64;
    let mut scale = 0.1f64;
    let mut frac_digits = 0;
    while i < w.len() && w[i].is_ascii_digit() {
        frac += f64::from(w[i] - b'0') * scale;
        scale /= 10.0;
        frac_digits += 1;
        i += 1;
    }
    if i != w.len() || (int_digits == 0 && frac_digits == 0) {
        return None;
    }
    let v = int as f64 + frac;
    Some(Obj::Real(if neg { -v } else { v }))
}

// ---------------------------------------------------------------- the file

#[derive(Clone, Copy, Debug)]
enum Entry {
    Free,
    Off(usize),
    Stm(u32, u32),
}

struct ObjStm {
    data: Vec<u8>,
    /// Object number and where it starts in `data`.
    index: Vec<(u32, usize)>,
}

#[derive(Clone, Debug)]
struct PageInfo {
    dict: Dict,
    resources: Obj,
    media: [f64; 4],
    crop: [f64; 4],
    rotate: i32,
}

#[derive(Default, Clone)]
struct Inherit {
    resources: Option<Obj>,
    media: Option<[f64; 4]>,
    crop: Option<[f64; 4]>,
    rotate: Option<i32>,
}

pub struct PdfFile {
    data: Vec<u8>,
    xref: HashMap<u32, Entry>,
    trailer: Dict,
    pages: Vec<PageInfo>,
    objstms: Mutex<HashMap<u32, Option<Arc<ObjStm>>>>,
}

/// A page drawn at some dpi: top-left first, three bytes a pixel.
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    /// False when the page draws no picture at all, so it isn't a scan.
    pub scanned: bool,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        i += hay[i..hay.len() - needle.len() + 1].iter().position(|&b| b == first)?;
        if hay[i..].starts_with(needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).rev().find(|&i| hay[i..].starts_with(needle))
}

impl PdfFile {
    /// Opens a PDF held in memory. Only the cross-references and the page tree are read here.
    pub fn open(bytes: Vec<u8>) -> Result<PdfFile, String> {
        let first_kb = &bytes[..bytes.len().min(2048)];
        if find(first_kb, b"%PDF-", 0).is_none() {
            return Err(tr("This doesn't look like a PDF file.").to_string());
        }
        let mut file = PdfFile { data: bytes, xref: HashMap::new(), trailer: Dict::new(), pages: Vec::new(), objstms: Mutex::new(HashMap::new()) };
        let mut ok = file.read_xrefs().is_some();
        if ok {
            ok = file.check_root();
        }
        if ok && file.trailer.contains_key("Encrypt") {
            return Err(tr("This PDF is locked with a password, which Limoniter can't open yet.").to_string());
        }
        if ok {
            file.pages = file.collect_pages();
            ok = !file.pages.is_empty();
        }
        if !ok {
            file.rebuild();
            if file.trailer.contains_key("Encrypt") {
                return Err(tr("This PDF is locked with a password, which Limoniter can't open yet.").to_string());
            }
            file.pages = file.collect_pages();
            if file.pages.is_empty() {
                file.pages = file.pages_by_search();
            }
            if file.pages.is_empty() {
                return Err(tr("No pages could be found in this PDF. It may be damaged.").to_string());
            }
        }
        Ok(file)
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The page's size in points, after the CropBox and the Rotate are applied.
    pub fn page_size(&self, page: usize) -> (f32, f32) {
        let Some(p) = self.pages.get(page) else { return (0.0, 0.0) };
        let (w, h) = ((p.crop[2] - p.crop[0]) as f32, (p.crop[3] - p.crop[1]) as f32);
        if p.rotate % 180 == 90 {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// The resolution of the biggest picture on the page, in dots per inch.
    pub fn scan_dpi(&self, page: usize) -> Option<f32> {
        let p = self.pages.get(page)?;
        let mut ctx = Ctx::new(self, p, None);
        ctx.run_page().ok()?;
        let max_area = ctx.measured.iter().map(|m| m.0).fold(0.0, f64::max);
        if max_area <= 0.0 {
            return None;
        }
        ctx.measured.iter().filter(|m| m.0 >= max_area * 0.5).map(|m| m.1).fold(None, |a: Option<f64>, d| Some(a.map_or(d, |a| a.max(d)))).map(|d| d as f32)
    }

    /// Draws the page's pictures at the given dpi, on white.
    pub fn render(&self, page: usize, dpi: f32) -> Result<PageImage, String> {
        let p = self.pages.get(page).ok_or_else(|| tr("There is no such page.").to_string())?;
        if !(dpi.is_finite() && dpi > 0.0) {
            return Err(tr("That resolution isn't possible.").to_string());
        }
        let (pw, ph) = self.page_size(page);
        let s = f64::from(dpi) / 72.0;
        let (w, h) = ((f64::from(pw) * s).ceil().max(1.0), (f64::from(ph) * s).ceil().max(1.0));
        if w > 30000.0 || h > 30000.0 || w * h > MAX_PIXELS as f64 {
            return Err(tr("This page is too big to draw at that resolution.").to_string());
        }
        let (w, h) = (w as usize, h as usize);
        let raster = vec![255u8; w * h * 3];
        let mut ctx = Ctx::new(self, p, Some(Raster { w, h, data: raster }));
        ctx.page_matrix = page_matrix(p, s);
        ctx.run_page()?;
        let scanned = ctx.drawn;
        let raster = ctx.target.take().map(|r| r.data).unwrap_or_default();
        Ok(PageImage { width: w as u32, height: h as u32, rgb: raster, scanned })
    }

    // ------------------------------------------------------------ cross-references

    fn read_xrefs(&mut self) -> Option<()> {
        let tail_start = self.data.len().saturating_sub(2048);
        let at = rfind(&self.data[tail_start..], b"startxref")? + tail_start;
        let mut lx = Lexer::new(&self.data, at + 9);
        let Tok::Obj(Obj::Int(first)) = lx.tok() else { return None };
        // Some files have junk before "%PDF-", which shifts every offset.
        let base = find(&self.data[..self.data.len().min(2048)], b"%PDF-", 0).unwrap_or(0);
        let mut next = Some(usize::try_from(first).ok()?.checked_add(base)?);
        let mut seen = HashSet::new();
        let mut first_section = true;
        while let Some(off) = next.take() {
            if !seen.insert(off) || seen.len() > 4096 {
                break;
            }
            let (entries, trailer) = self.read_section(off, base)?;
            for (n, e) in entries {
                self.xref.entry(n).or_insert(e);
            }
            if let Some(xs) = trailer.get("XRefStm").and_then(Obj::int)
                && let Some((entries, _)) = usize::try_from(xs).ok().and_then(|o| o.checked_add(base)).and_then(|o| self.read_section(o, base))
            {
                for (n, e) in entries {
                    self.xref.entry(n).or_insert(e);
                }
            }
            next = trailer.get("Prev").and_then(Obj::int).and_then(|p| usize::try_from(p).ok()).and_then(|p| p.checked_add(base));
            if first_section {
                self.trailer = trailer;
                first_section = false;
            } else {
                for (k, v) in trailer {
                    self.trailer.entry(k).or_insert(v);
                }
            }
        }
        if self.xref.is_empty() {
            None
        } else {
            Some(())
        }
    }

    fn read_section(&self, off: usize, base: usize) -> Option<(Vec<(u32, Entry)>, Dict)> {
        let mut lx = Lexer::new(&self.data, off);
        lx.skip_ws();
        if lx.starts_with(b"xref") {
            lx.pos += 4;
            let mut entries = Vec::new();
            loop {
                lx.skip_ws();
                if lx.starts_with(b"trailer") {
                    lx.pos += 7;
                    break;
                }
                let Tok::Obj(Obj::Int(mut first)) = lx.tok() else { return None };
                let Tok::Obj(Obj::Int(count)) = lx.tok() else { return None };
                if count < 0 || first < 0 || count as usize > self.data.len() / 10 + 1 {
                    return None;
                }
                for i in 0..count {
                    let Tok::Obj(Obj::Int(o)) = lx.tok() else { return None };
                    let Tok::Obj(Obj::Int(g)) = lx.tok() else { return None };
                    let Tok::Kw(k) = lx.tok() else { return None };
                    // A table that starts at 1 but whose first entry is the free head object really starts at 0.
                    if i == 0 && first == 1 && k == b"f" && g == 65535 {
                        first = 0;
                    }
                    let num = u32::try_from(first + i).ok()?;
                    if k == b"n" {
                        if o > 0 {
                            entries.push((num, Entry::Off(usize::try_from(o).ok()?.checked_add(base)?)));
                        }
                    } else {
                        entries.push((num, Entry::Free));
                    }
                }
            }
            let Val::Obj(Obj::Dict(trailer)) = lx.value(0, true) else { return None };
            return Some((entries, trailer));
        }
        let (_, _, obj) = self.parse_indirect(off)?;
        let Obj::Stream(s) = obj else { return None };
        if s.dict.get("Type").and_then(Obj::name) != Some("XRef") {
            return None;
        }
        let raw = self.data.get(s.start..s.start + s.len)?;
        let (data, _) = self.decode_filters(&s.dict, raw).ok()?;
        let w: Vec<usize> = s.dict.get("W")?.arr()?.iter().filter_map(|o| o.int()).filter_map(|v| usize::try_from(v).ok()).collect();
        if w.len() != 3 || w.iter().any(|&v| v > 8) {
            return None;
        }
        let size = s.dict.get("Size").and_then(Obj::int).unwrap_or(0).max(0);
        let index: Vec<i64> = match s.dict.get("Index").and_then(Obj::arr) {
            Some(a) => a.iter().filter_map(Obj::int).collect(),
            None => vec![0, size],
        };
        let row = w[0] + w[1] + w[2];
        if row == 0 {
            return None;
        }
        let mut entries = Vec::new();
        let mut pos = 0;
        for pair in index.as_chunks::<2>().0 {
            for i in 0..pair[1].max(0) {
                let Some(r) = data.get(pos..pos + row) else { break };
                pos += row;
                let field = |from: usize, len: usize| r[from..from + len].iter().fold(0u64, |a, &b| (a << 8) | u64::from(b));
                let t = if w[0] == 0 { 1 } else { field(0, w[0]) };
                let (a, b) = (field(w[0], w[1]), field(w[0] + w[1], w[2]));
                let num = u32::try_from(pair[0] + i).ok()?;
                match t {
                    0 => entries.push((num, Entry::Free)),
                    1 => entries.push((num, Entry::Off(usize::try_from(a).ok()?.checked_add(base)?))),
                    2 => entries.push((num, Entry::Stm(u32::try_from(a).ok()?, u32::try_from(b).ok()?))),
                    _ => {}
                }
            }
        }
        Some((entries, s.dict.clone()))
    }

    fn check_root(&self) -> bool {
        let Some(root) = self.trailer.get("Root") else { return false };
        let root = self.resolve(root);
        let Some(d) = root.dict() else { return false };
        d.contains_key("Pages")
    }

    /// Finds every "N G obj" in the file and takes the last definition of each: for files whose tables are wrong.
    fn rebuild(&mut self) {
        self.xref.clear();
        self.objstms.lock().map(|mut m| m.clear()).ok();
        let d = &self.data;
        let mut found: Vec<(u32, usize)> = Vec::new();
        let mut i = 0;
        while let Some(p) = find(d, b"obj", i) {
            i = p + 3;
            // Walk back over "N G " in front of it.
            let mut j = p;
            while j > 0 && is_ws(d[j - 1]) {
                j -= 1;
            }
            let g_end = j;
            while j > 0 && d[j - 1].is_ascii_digit() {
                j -= 1;
            }
            if j == g_end || j == 0 || !is_ws(d[j - 1]) {
                continue;
            }
            while j > 0 && is_ws(d[j - 1]) {
                j -= 1;
            }
            let n_end = j;
            while j > 0 && d[j - 1].is_ascii_digit() {
                j -= 1;
            }
            if j == n_end || n_end - j > 10 {
                continue;
            }
            if let Some(n) = std::str::from_utf8(&d[j..n_end]).ok().and_then(|s| s.parse::<u32>().ok()) {
                found.push((n, j));
            }
        }
        for &(n, off) in &found {
            self.xref.insert(n, Entry::Off(off));
        }
        // Trailers, in the order they come: later ones win.
        let mut trailer = Dict::new();
        let mut i = 0;
        while let Some(p) = find(&self.data, b"trailer", i) {
            i = p + 7;
            let mut lx = Lexer::new(&self.data, p + 7);
            if let Val::Obj(Obj::Dict(t)) = lx.value(0, true) {
                for (k, v) in t {
                    trailer.insert(k, v);
                }
            }
        }
        // Cross-reference streams carry the trailer's entries; object streams hold more objects.
        let mut stm_nums = Vec::new();
        let mut catalog = None;
        for &(n, off) in &found {
            let mut lx = Lexer::new(&self.data, off);
            let (Tok::Obj(_), Tok::Obj(_), Tok::Kw(_)) = (lx.tok(), lx.tok(), lx.tok()) else { continue };
            let Val::Obj(Obj::Dict(dict)) = lx.value(0, true) else { continue };
            match dict.get("Type").and_then(Obj::name) {
                Some("XRef") => {
                    for k in ["Root", "Encrypt", "Info"] {
                        if let Some(v) = dict.get(k) {
                            trailer.insert(k.to_string(), v.clone());
                        }
                    }
                }
                Some("ObjStm") => stm_nums.push(n),
                Some("Catalog") => catalog = Some(n),
                _ => {}
            }
        }
        for n in stm_nums {
            if let Some(stm) = self.objstm(n) {
                for (k, (num, _)) in stm.index.iter().enumerate() {
                    self.xref.entry(*num).or_insert(Entry::Stm(n, k as u32));
                }
            }
        }
        if !trailer.contains_key("Root") || !self.check_root_in(&trailer) {
            if let Some(c) = catalog {
                trailer.insert("Root".into(), Obj::Ref(c, 0));
            } else if let Some(n) = self.xref.keys().copied().collect::<Vec<_>>().into_iter().find(|&n| self.get_obj(n).dict().and_then(|d| d.get("Type")).and_then(Obj::name) == Some("Catalog")) {
                trailer.insert("Root".into(), Obj::Ref(n, 0));
            }
        }
        self.trailer = trailer;
    }

    fn check_root_in(&self, trailer: &Dict) -> bool {
        trailer.get("Root").map(|r| self.resolve(r)).and_then(|r| r.dict().map(|d| d.contains_key("Pages"))).unwrap_or(false)
    }

    // ------------------------------------------------------------ objects

    /// Reads "N G obj ... endobj" at a file offset.
    fn parse_indirect(&self, off: usize) -> Option<(u32, u16, Obj)> {
        let mut lx = Lexer::new(&self.data, off);
        let Tok::Obj(Obj::Int(n)) = lx.tok() else { return None };
        let Tok::Obj(Obj::Int(g)) = lx.tok() else { return None };
        let Tok::Kw(k) = lx.tok() else { return None };
        if k != b"obj" {
            return None;
        }
        let Val::Obj(obj) = lx.value(0, true) else { return Some((n as u32, g as u16, Obj::Null)) };
        if let Obj::Dict(dict) = obj {
            lx.skip_ws();
            if lx.starts_with(b"stream") {
                let mut p = lx.pos + 6;
                if self.data.get(p) == Some(&b'\r') {
                    p += 1;
                }
                if self.data.get(p) == Some(&b'\n') {
                    p += 1;
                }
                let declared = match dict.get("Length") {
                    Some(Obj::Int(l)) => usize::try_from(*l).ok(),
                    Some(r @ Obj::Ref(..)) => self.resolve_light(r).int().and_then(|l| usize::try_from(l).ok()),
                    _ => None,
                };
                let len = declared.filter(|&l| {
                    p.checked_add(l).is_some_and(|e| {
                        let mut t = Lexer::new(&self.data, e);
                        t.skip_ws();
                        e <= self.data.len() && t.starts_with(b"endstream")
                    })
                });
                let len = match len {
                    Some(l) => l,
                    None => match find(&self.data, b"endstream", p) {
                        Some(e) => {
                            let mut e = e;
                            if e > p && self.data[e - 1] == b'\n' {
                                e -= 1;
                            }
                            if e > p && self.data[e - 1] == b'\r' {
                                e -= 1;
                            }
                            e - p
                        }
                        None => self.data.len().saturating_sub(p),
                    },
                };
                return Some((n as u32, g as u16, Obj::Stream(Box::new(Stream { dict, start: p, len }))));
            }
            return Some((n as u32, g as u16, Obj::Dict(dict)));
        }
        Some((n as u32, g as u16, obj))
    }

    /// Like `resolve`, for the one place (a stream's length) where recursion could loop on a damaged file.
    fn resolve_light(&self, o: &Obj) -> Obj {
        match o {
            Obj::Ref(n, _) => match self.xref.get(n) {
                Some(Entry::Off(off)) => {
                    let mut lx = Lexer::new(&self.data, *off);
                    match (lx.tok(), lx.tok(), lx.tok(), lx.value(0, false)) {
                        (Tok::Obj(_), Tok::Obj(_), Tok::Kw(_), Val::Obj(v)) => v,
                        _ => Obj::Null,
                    }
                }
                _ => Obj::Null,
            },
            other => other.clone(),
        }
    }

    fn objstm(&self, num: u32) -> Option<Arc<ObjStm>> {
        if let Ok(cache) = self.objstms.lock()
            && let Some(c) = cache.get(&num)
        {
            return c.clone();
        }
        let built = (|| {
            let Some(Entry::Off(off)) = self.xref.get(&num).copied() else { return None };
            let (_, _, obj) = self.parse_indirect(off)?;
            let Obj::Stream(s) = obj else { return None };
            let raw = self.data.get(s.start..s.start.checked_add(s.len)?)?;
            let (data, _) = self.decode_filters(&s.dict, raw).ok()?;
            let n = s.dict.get("N").and_then(Obj::int)?.max(0) as usize;
            let first = usize::try_from(s.dict.get("First").and_then(Obj::int)?).ok()?;
            let mut lx = Lexer::new(&data, 0);
            let mut index = Vec::new();
            for _ in 0..n.min(data.len() / 2 + 1) {
                let (Tok::Obj(Obj::Int(a)), Tok::Obj(Obj::Int(b))) = (lx.tok(), lx.tok()) else { break };
                index.push((u32::try_from(a).ok()?, first.checked_add(usize::try_from(b).ok()?)?));
            }
            Some(Arc::new(ObjStm { data, index }))
        })();
        if let Ok(mut cache) = self.objstms.lock() {
            cache.insert(num, built.clone());
        }
        built
    }

    fn get_obj(&self, num: u32) -> Obj {
        match self.xref.get(&num) {
            Some(Entry::Off(off)) => match self.parse_indirect(*off) {
                Some((n, _, o)) if n == num => o,
                _ => Obj::Null,
            },
            Some(Entry::Stm(stm, _)) => {
                let Some(s) = self.objstm(*stm) else { return Obj::Null };
                let Some(&(_, off)) = s.index.iter().find(|e| e.0 == num) else { return Obj::Null };
                let mut lx = Lexer::new(&s.data, off);
                match lx.value(0, true) {
                    Val::Obj(o) => o,
                    _ => Obj::Null,
                }
            }
            _ => Obj::Null,
        }
    }

    /// Follows references (a few levels at most) to the object itself.
    fn resolve(&self, o: &Obj) -> Obj {
        let mut cur = o.clone();
        for _ in 0..16 {
            match cur {
                Obj::Ref(n, _) => cur = self.get_obj(n),
                other => return other,
            }
        }
        Obj::Null
    }

    fn get(&self, d: &Dict, key: &str) -> Obj {
        d.get(key).map_or(Obj::Null, |o| self.resolve(o))
    }

    fn rect(&self, o: &Obj) -> Option<[f64; 4]> {
        let a = self.resolve(o);
        let v: Vec<f64> = a.arr()?.iter().filter_map(|x| self.resolve(x).num()).collect();
        if v.len() != 4 || v.iter().any(|x| !x.is_finite()) {
            return None;
        }
        Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
    }

    fn raw(&self, s: &Stream) -> &[u8] {
        self.data.get(s.start..s.start.saturating_add(s.len).min(self.data.len())).unwrap_or(&[])
    }

    // ------------------------------------------------------------ pages

    fn collect_pages(&self) -> Vec<PageInfo> {
        let mut out = Vec::new();
        let Some(root) = self.trailer.get("Root") else { return out };
        let root = self.resolve(root);
        let Some(pages) = root.dict().and_then(|d| d.get("Pages")) else { return out };
        let mut visited = HashSet::new();
        let mut budget = 2_000_000usize;
        self.walk(pages, &Inherit::default(), &mut out, &mut visited, 0, &mut budget);
        out
    }

    fn walk(&self, node: &Obj, inh: &Inherit, out: &mut Vec<PageInfo>, visited: &mut HashSet<u32>, depth: u32, budget: &mut usize) {
        if depth > 64 || *budget == 0 || out.len() > 200_000 {
            return;
        }
        *budget -= 1;
        if let Obj::Ref(n, _) = node
            && !visited.insert(*n)
        {
            return;
        }
        let obj = self.resolve(node);
        let Some(dict) = obj.dict() else { return };
        let mut inh = inh.clone();
        if let Some(r) = dict.get("Resources") {
            inh.resources = Some(r.clone());
        }
        if let Some(r) = dict.get("MediaBox").and_then(|o| self.rect(o)) {
            inh.media = Some(r);
        }
        if let Some(r) = dict.get("CropBox").and_then(|o| self.rect(o)) {
            inh.crop = Some(r);
        }
        if let Some(r) = dict.get("Rotate").map(|o| self.resolve(o)).and_then(|o| o.int()) {
            inh.rotate = Some(r as i32);
        }
        let kids = self.get(dict, "Kids");
        if let Some(kids) = kids.arr() {
            for k in kids {
                self.walk(k, &inh, out, visited, depth + 1, budget);
            }
        } else if dict.get("Type").and_then(Obj::name) != Some("Pages") {
            out.push(make_page(dict.clone(), &inh));
        }
    }

    /// A last resort for files whose page tree is lost: every object that says it is a page.
    fn pages_by_search(&self) -> Vec<PageInfo> {
        let mut nums: Vec<u32> = self.xref.keys().copied().collect();
        nums.sort_unstable();
        let mut out = Vec::new();
        for n in nums {
            let obj = self.get_obj(n);
            let Some(d) = obj.dict() else { continue };
            if d.get("Type").and_then(Obj::name) != Some("Page") {
                continue;
            }
            let mut inh = Inherit::default();
            let mut cur = d.clone();
            for _ in 0..32 {
                if inh.resources.is_none() {
                    inh.resources = cur.get("Resources").cloned();
                }
                if inh.media.is_none() {
                    inh.media = cur.get("MediaBox").and_then(|o| self.rect(o));
                }
                if inh.crop.is_none() {
                    inh.crop = cur.get("CropBox").and_then(|o| self.rect(o));
                }
                if inh.rotate.is_none() {
                    inh.rotate = cur.get("Rotate").map(|o| self.resolve(o)).and_then(|o| o.int()).map(|r| r as i32);
                }
                let parent = self.get(&cur, "Parent");
                match parent.dict() {
                    Some(p) => cur = p.clone(),
                    None => break,
                }
            }
            out.push(make_page(d.clone(), &inh));
        }
        out
    }
}

fn make_page(dict: Dict, inh: &Inherit) -> PageInfo {
    let media = inh.media.filter(|m| m[2] > m[0] && m[3] > m[1]).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let crop = inh
        .crop
        .map(|c| [c[0].max(media[0]), c[1].max(media[1]), c[2].min(media[2]), c[3].min(media[3])])
        .filter(|c| c[2] > c[0] && c[3] > c[1])
        .unwrap_or(media);
    let rotate = inh.rotate.unwrap_or(0).rem_euclid(360) / 90 * 90;
    PageInfo { dict, resources: inh.resources.clone().unwrap_or(Obj::Null), media, crop, rotate }
}

// ---------------------------------------------------------------- matrices

type Mat = [f64; 6];

/// Applies `a` first, then `b`.
fn mul(a: &Mat, b: &Mat) -> Mat {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn apply(m: &Mat, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn invert(m: &Mat) -> Option<Mat> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(m[4] * a + m[5] * c), -(m[4] * b + m[5] * d)])
}

/// From the page's user space to pixels (down from the top left), with the rotation and the crop box applied.
fn page_matrix(p: &PageInfo, s: f64) -> Mat {
    let [x0, y0, x1, y1] = p.crop;
    let m: Mat = match p.rotate {
        90 => [0.0, 1.0, 1.0, 0.0, -y0, -x0],
        180 => [-1.0, 0.0, 0.0, 1.0, x1, -y0],
        270 => [0.0, -1.0, -1.0, 0.0, y1, x1],
        _ => [1.0, 0.0, 0.0, -1.0, -x0, y1],
    };
    mul(&m, &[s, 0.0, 0.0, s, 0.0, 0.0])
}

// ---------------------------------------------------------------- filters

fn ascii_hex(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut half: Option<u8> = None;
    for &c in d {
        if c == b'>' {
            break;
        }
        if let Some(v) = (c as char).to_digit(16) {
            match half.take() {
                Some(h) => out.push(h * 16 + v as u8),
                None => half = Some(v as u8),
            }
        }
    }
    if let Some(h) = half {
        out.push(h * 16);
    }
    out
}

fn ascii85(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut group = [0u32; 5];
    let mut n = 0;
    let mut i = 0;
    if d.starts_with(b"<~") {
        i = 2;
    }
    while i < d.len() {
        let c = d[i];
        i += 1;
        match c {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
            b'!'..=b'u' => {
                group[n] = u32::from(c - b'!');
                n += 1;
                if n == 5 {
                    let v = group.iter().fold(0u64, |a, &g| a * 85 + u64::from(g));
                    out.extend_from_slice(&(v as u32).to_be_bytes());
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 1 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let v = group.iter().fold(0u64, |a, &g| a * 85 + u64::from(g));
        out.extend_from_slice(&(v as u32).to_be_bytes()[..n - 1]);
    }
    out
}

fn run_length(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < d.len() {
        let n = d[i] as usize;
        i += 1;
        match n {
            0..=127 => {
                let end = (i + n + 1).min(d.len());
                out.extend_from_slice(&d[i..end]);
                i = end;
            }
            128 => break,
            _ => {
                if let Some(&b) = d.get(i) {
                    out.extend(std::iter::repeat_n(b, 257 - n));
                }
                i += 1;
            }
        }
        if out.len() > MAX_DECODED {
            return Err(tr("A stream in this PDF is too big.").to_string());
        }
    }
    Ok(out)
}

fn lzw(d: &[u8], early: usize) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    // Entries from code 258: the code before it, and the byte added.
    let mut table: Vec<(u16, u8)> = Vec::with_capacity(4096);
    let (mut bitbuf, mut bits) = (0u32, 0u32);
    let mut pos = 0;
    let mut width = 9u32;
    let mut prev: Option<u16> = None;
    let mut tmp: Vec<u8> = Vec::new();
    let expand = |table: &[(u16, u8)], mut code: u16, tmp: &mut Vec<u8>| {
        tmp.clear();
        while code >= 258 {
            let Some(&(p, b)) = table.get(code as usize - 258) else { break };
            tmp.push(b);
            code = p;
            if tmp.len() > 5000 {
                break;
            }
        }
        if code < 256 {
            tmp.push(code as u8);
        }
        tmp.reverse();
    };
    loop {
        while bits < width {
            let Some(&b) = d.get(pos) else { return Ok(out) };
            pos += 1;
            bitbuf = (bitbuf << 8) | u32::from(b);
            bits += 8;
        }
        let code = ((bitbuf >> (bits - width)) & ((1 << width) - 1)) as u16;
        bits -= width;
        bitbuf &= (1 << bits) - 1;
        match code {
            256 => {
                table.clear();
                width = 9;
                prev = None;
                continue;
            }
            257 => break,
            _ => {}
        }
        let next = 258 + table.len() as u16;
        match prev {
            None => {
                if code >= 256 {
                    break;
                }
                out.push(code as u8);
            }
            Some(p) => {
                if code < next {
                    expand(&table, code, &mut tmp);
                    let first = tmp.first().copied().unwrap_or(0);
                    if table.len() < 3838 {
                        table.push((p, first));
                    }
                    out.extend_from_slice(&tmp);
                } else if code == next {
                    expand(&table, p, &mut tmp);
                    let first = tmp.first().copied().unwrap_or(0);
                    tmp.push(first);
                    if table.len() < 3838 {
                        table.push((p, first));
                    }
                    out.extend_from_slice(&tmp);
                } else {
                    break;
                }
            }
        }
        prev = Some(code);
        let next = 258 + table.len();
        if next + early >= 1 << width && width < 12 {
            width += 1;
        }
        if out.len() > MAX_DECODED {
            return Err(tr("A stream in this PDF is too big.").to_string());
        }
    }
    Ok(out)
}

fn flate(d: &[u8]) -> Result<Vec<u8>, String> {
    use miniz_oxide::inflate::{decompress_to_vec_with_limit, decompress_to_vec_zlib_with_limit};
    let attempt = decompress_to_vec_zlib_with_limit(d, MAX_DECODED);
    match attempt {
        Ok(v) => Ok(v),
        Err(e) if !e.output.is_empty() => Ok(e.output),
        Err(_) => {
            // Some writers leave the zlib header off.
            match decompress_to_vec_with_limit(d, MAX_DECODED) {
                Ok(v) => Ok(v),
                Err(e) if !e.output.is_empty() => Ok(e.output),
                Err(_) => Err(tr("A compressed stream in this PDF is damaged.").to_string()),
            }
        }
    }
}

fn get_bits(row: &[u8], i: usize, bpc: usize) -> u32 {
    let bit = i * bpc;
    let Some(&b) = row.get(bit / 8) else { return 0 };
    if bpc >= 8 {
        let mut v = 0u32;
        for k in 0..bpc / 8 {
            v = (v << 8) | u32::from(row.get(bit / 8 + k).copied().unwrap_or(0));
        }
        v
    } else {
        (u32::from(b) >> (8 - bpc - bit % 8)) & ((1 << bpc) - 1)
    }
}

fn put_bits(row: &mut [u8], i: usize, bpc: usize, v: u32) {
    let bit = i * bpc;
    if bpc >= 8 {
        for k in 0..bpc / 8 {
            if let Some(b) = row.get_mut(bit / 8 + k) {
                *b = (v >> (8 * (bpc / 8 - 1 - k))) as u8;
            }
        }
    } else if let Some(b) = row.get_mut(bit / 8) {
        let shift = 8 - bpc - bit % 8;
        let mask = (((1u32 << bpc) - 1) << shift) as u8;
        *b = (*b & !mask) | (((v << shift) as u8) & mask);
    }
}

/// Undoes the PNG and TIFF predictors that Flate and LZW streams may carry.
fn undo_predictor(data: Vec<u8>, parms: Option<&Dict>) -> Vec<u8> {
    let Some(p) = parms else { return data };
    let get = |k: &str, d: i64| p.get(k).and_then(Obj::int).unwrap_or(d);
    let predictor = get("Predictor", 1);
    if predictor < 2 {
        return data;
    }
    let colors = get("Colors", 1).clamp(1, 64) as usize;
    let bpc = get("BitsPerComponent", 8).clamp(1, 16) as usize;
    let columns = get("Columns", 1).clamp(1, 1 << 24) as usize;
    let row_bytes = (colors * bpc * columns).div_ceil(8);
    let bpp = (colors * bpc).div_ceil(8).max(1);
    if predictor == 2 {
        let mut out = data;
        for row in out.chunks_mut(row_bytes) {
            if bpc == 8 {
                for i in bpp..row.len() {
                    row[i] = row[i].wrapping_add(row[i - bpp]);
                }
            } else {
                let n = row.len() * 8 / bpc;
                for i in colors..n {
                    let v = get_bits(row, i, bpc).wrapping_add(get_bits(row, i - colors, bpc)) & ((1u32 << bpc) - 1);
                    put_bits(row, i, bpc, v);
                }
            }
        }
        return out;
    }
    // PNG: a tag byte opens every row.
    let stride = row_bytes + 1;
    let rows = data.len().div_ceil(stride);
    let mut out = vec![0u8; rows * row_bytes];
    for r in 0..rows {
        let src = &data[r * stride..data.len().min((r + 1) * stride)];
        let Some((&tag, line)) = src.split_first() else { break };
        let (done, rest) = out.split_at_mut(r * row_bytes);
        let prev = if r > 0 { Some(&done[(r - 1) * row_bytes..]) } else { None };
        let cur = &mut rest[..row_bytes];
        cur[..line.len()].copy_from_slice(line);
        for i in 0..row_bytes {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev.map_or(0, |p| p[i]);
            let c = if i >= bpp { prev.map_or(0, |p| p[i - bpp]) } else { 0 };
            let add = match tag {
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let (pa, pb, pc) = (i32::from(a), i32::from(b), i32::from(c));
                    let p = pa + pb - pc;
                    let (da, db, dc) = ((p - pa).abs(), (p - pb).abs(), (p - pc).abs());
                    if da <= db && da <= dc {
                        a
                    } else if db <= dc {
                        b
                    } else {
                        c
                    }
                }
                _ => 0,
            };
            cur[i] = cur[i].wrapping_add(add);
        }
    }
    out
}

/// What a picture filter (JPEG, fax, JBIG2, JPEG 2000) tells about the data it made.
#[derive(Clone, Copy, Debug)]
struct ImgInfo {
    w: usize,
    h: usize,
    ncomp: usize,
    bpc: u8,
    /// Colours already final RGB (a YCCK JPEG, which the decoder turns into RGB itself): no colour space or Decode applies.
    done: bool,
}

fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => Err(tr("A picture in this PDF is damaged.").to_string()),
    }
}

struct RowSink {
    cols: usize,
    stride: usize,
    black_is_1: bool,
    max_rows: usize,
    rows: usize,
    out: Vec<u8>,
}

impl hayro_ccitt::Decoder for RowSink {
    fn push_row(&mut self, changes: &[u32]) {
        if self.rows >= self.max_rows {
            return;
        }
        self.rows += 1;
        let start = self.out.len();
        self.out.resize(start + self.stride, if self.black_is_1 { 0x00 } else { 0xFF });
        let row = &mut self.out[start..];
        let mut x = 0usize;
        let mut black = false;
        let paint = |from: usize, to: usize, row: &mut [u8], on: bool| {
            if !on {
                return;
            }
            for i in from.min(self.cols)..to.min(self.cols) {
                let mask = 0x80u8 >> (i % 8);
                if self.black_is_1 {
                    row[i / 8] |= mask;
                } else {
                    row[i / 8] &= !mask;
                }
            }
        };
        for &c in changes {
            paint(x, c as usize, row, black);
            x = x.max(c as usize);
            black = !black;
        }
        paint(x, self.cols, row, black);
    }
}

fn ccitt(data: &[u8], parms: Option<&Dict>, dict: &Dict) -> Result<(Vec<u8>, ImgInfo), String> {
    let get = |k: &str| parms.and_then(|p| p.get(k));
    let k = get("K").and_then(Obj::int).unwrap_or(0);
    let cols = get("Columns").and_then(Obj::int).unwrap_or(1728).clamp(1, 1 << 20) as usize;
    let height = dict.get("Height").and_then(Obj::int).unwrap_or(0).max(0) as usize;
    let rows = get("Rows").and_then(Obj::int).unwrap_or(0).max(0) as usize;
    let flag = |k: &str, d: bool| match get(k) {
        Some(Obj::Bool(b)) => *b,
        _ => d,
    };
    let want = if rows > 0 { rows } else { height };
    let max_rows = if want > 0 { want } else { 1 << 16 };
    if cols.saturating_mul(max_rows) > MAX_PIXELS {
        return Err(tr("A picture in this PDF is too big.").to_string());
    }
    let settings = hayro_ccitt::DecodeSettings {
        columns: cols as u32,
        rows: want as u32,
        end_of_block: flag("EndOfBlock", true),
        end_of_line: flag("EndOfLine", false),
        rows_are_byte_aligned: flag("EncodedByteAlign", false),
        encoding: match k {
            k if k < 0 => hayro_ccitt::EncodingMode::Group4,
            0 => hayro_ccitt::EncodingMode::Group3_1D,
            _ => hayro_ccitt::EncodingMode::Group3_2D,
        },
        strict: false,
        cancel: None,
    };
    let black_is_1 = flag("BlackIs1", false);
    let stride = cols.div_ceil(8);
    let mut sink = RowSink { cols, stride, black_is_1, max_rows, rows: 0, out: Vec::new() };
    // A damaged fax stream still gives the rows before the damage.
    let _ = guarded(|| hayro_ccitt::decode(data, &mut sink, &settings).map_err(|_| String::new()));
    if sink.rows == 0 {
        return Err(tr("A fax picture in this PDF couldn't be read.").to_string());
    }
    let h = if want > 0 { want } else { sink.rows };
    sink.out.resize(h * stride, if black_is_1 { 0x00 } else { 0xFF });
    Ok((sink.out, ImgInfo { w: cols, h, ncomp: 1, bpc: 1, done: false }))
}

fn jbig2(data: &[u8], globals: Option<&[u8]>) -> Result<(Vec<u8>, ImgInfo), String> {
    guarded(|| {
        let bad = || tr("A JBIG2 picture in this PDF couldn't be read.").to_string();
        let settings = hayro_jbig2::DecodeSettings::default();
        let globals = match globals {
            Some(g) => Some(hayro_jbig2::Globals::new(g, &settings).map_err(|_| bad())?),
            None => None,
        };
        let page = hayro_jbig2::Page::new_embedded(data, globals.as_ref(), &settings).map_err(|_| bad())?;
        let bitmap = page.decode().map_err(|_| bad())?;
        let (w, h) = (bitmap.width() as usize, bitmap.height() as usize);
        if w.saturating_mul(h) > MAX_PIXELS {
            return Err(tr("A picture in this PDF is too big.").to_string());
        }
        let stride = w.div_ceil(8);
        let mut out = Vec::with_capacity(stride * h);
        for row in bitmap.rows() {
            // The decoder has black as 1; PDF wants it as 0, like DeviceGray.
            out.extend(row.iter().flat_map(|w| (!w).to_be_bytes()).take(stride));
        }
        out.resize(stride * h, 0xFF);
        Ok((out, ImgInfo { w, h, ncomp: 1, bpc: 1, done: false }))
    })
}

fn jpx(data: &[u8]) -> Result<(Vec<u8>, ImgInfo), String> {
    guarded(|| {
        let bad = || tr("A JPEG 2000 picture in this PDF couldn't be read.").to_string();
        let image = hayro_jpeg2000::Image::new(data, &hayro_jpeg2000::DecodeSettings::default()).map_err(|_| bad())?;
        let (w, h) = (image.width() as usize, image.height() as usize);
        if w.saturating_mul(h) > MAX_PIXELS {
            return Err(tr("A picture in this PDF is too big.").to_string());
        }
        let alpha = image.has_alpha();
        let colour = match image.color_space() {
            hayro_jpeg2000::ColorSpace::Gray => 1,
            hayro_jpeg2000::ColorSpace::RGB => 3,
            hayro_jpeg2000::ColorSpace::CMYK => 4,
            other => usize::from(other.num_channels()),
        };
        let mut ctx = hayro_jpeg2000::DecoderContext::default();
        let decoded = image.decode(&mut ctx).map_err(|_| bad())?;
        let raw = decoded.data_u8().map_err(|_| bad())?;
        let all = if alpha { colour + 1 } else { colour };
        if all == 0 || raw.len() < w * h * all {
            return Err(bad());
        }
        let out = if alpha {
            raw.chunks_exact(all).flat_map(|p| p[..colour].iter().copied()).collect()
        } else {
            raw
        };
        Ok((out, ImgInfo { w, h, ncomp: colour, bpc: 8, done: false }))
    })
}

fn dct(data: &[u8]) -> Result<(Vec<u8>, ImgInfo), String> {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    guarded(|| {
        let bad = || tr("A JPEG picture in this PDF couldn't be read.").to_string();
        let mut options = DecoderOptions::default().set_max_width(1 << 16).set_max_height(1 << 16);
        let mut probe = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
        probe.decode_headers().map_err(|_| bad())?;
        let ycck = probe.input_colorspace() == Some(ColorSpace::YCCK);
        let (out_space, ncomp) = match probe.input_colorspace() {
            Some(ColorSpace::Luma) | Some(ColorSpace::LumaA) => (ColorSpace::Luma, 1),
            Some(ColorSpace::CMYK) => (ColorSpace::CMYK, 4),
            _ => (ColorSpace::RGB, 3),
        };
        options = options.jpeg_set_out_colorspace(out_space);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
        let pixels = decoder.decode().map_err(|_| bad())?;
        let (w, h) = decoder.dimensions().ok_or_else(bad)?;
        if pixels.len() < w * h * ncomp {
            return Err(bad());
        }
        Ok((pixels, ImgInfo { w, h, ncomp, bpc: 8, done: ycck }))
    })
}

impl PdfFile {
    /// Runs a stream's filters. The last may be a picture filter, which says what the data is.
    fn decode_filters(&self, dict: &Dict, raw: &[u8]) -> Result<(Vec<u8>, Option<ImgInfo>), String> {
        let filters: Vec<String> = match self.get(dict, "Filter") {
            Obj::Name(n) => vec![n],
            Obj::Arr(a) => a.iter().filter_map(|o| self.resolve(o).name().map(String::from)).collect(),
            _ => Vec::new(),
        };
        let parms: Vec<Option<Dict>> = match self.get(dict, "DecodeParms") {
            Obj::Dict(d) => vec![Some(d)],
            Obj::Arr(a) => a.iter().map(|o| self.resolve(o).dict().cloned()).collect(),
            _ => Vec::new(),
        };
        let mut data = raw.to_vec();
        let mut info = None;
        for (i, f) in filters.iter().enumerate() {
            let p = parms.get(i).and_then(|p| p.as_ref());
            info = None;
            data = match f.as_str() {
                "ASCIIHexDecode" | "AHx" => ascii_hex(&data),
                "ASCII85Decode" | "A85" => ascii85(&data),
                "RunLengthDecode" | "RL" => run_length(&data)?,
                "FlateDecode" | "Fl" => undo_predictor(flate(&data)?, p),
                "LZWDecode" | "LZW" => {
                    let early = p.and_then(|p| p.get("EarlyChange")).and_then(Obj::int).unwrap_or(1);
                    undo_predictor(lzw(&data, usize::from(early != 0))?, p)
                }
                "CCITTFaxDecode" | "CCF" => {
                    let (d, inf) = ccitt(&data, p, dict)?;
                    info = Some(inf);
                    d
                }
                "DCTDecode" | "DCT" => {
                    let (d, inf) = dct(&data)?;
                    info = Some(inf);
                    d
                }
                "JPXDecode" => {
                    let (d, inf) = jpx(&data)?;
                    info = Some(inf);
                    d
                }
                "JBIG2Decode" => {
                    let globals = match p.map(|p| self.get(p, "JBIG2Globals")) {
                        Some(Obj::Stream(s)) => Some(self.decode_filters(&s.dict, self.raw(&s))?.0),
                        _ => None,
                    };
                    let (d, inf) = jbig2(&data, globals.as_deref())?;
                    info = Some(inf);
                    d
                }
                "Crypt" => data,
                _ => return Err(tr("This PDF uses a kind of compression Limoniter doesn't know.").to_string()),
            };
        }
        Ok((data, info))
    }

    fn stream_data(&self, s: &Stream) -> Result<Vec<u8>, String> {
        Ok(self.decode_filters(&s.dict, self.raw(s))?.0)
    }
}

// ---------------------------------------------------------------- colour

#[derive(Clone, Debug)]
enum Cs {
    Gray,
    Rgb,
    Cmyk,
    Indexed(Box<Cs>, usize, Vec<u8>),
    /// Separation and DeviceN: shown as grey, the more ink the darker.
    Tint(usize),
    Pattern,
}

impl Cs {
    fn ncomp(&self) -> usize {
        match self {
            Cs::Gray | Cs::Indexed(..) => 1,
            Cs::Rgb => 3,
            Cs::Cmyk => 4,
            Cs::Tint(n) => *n,
            Cs::Pattern => 0,
        }
    }

    /// Components in 0..1 (an index for Indexed) to RGB.
    fn rgb(&self, c: &[f32]) -> [u8; 3] {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let at = |i: usize| c.get(i).copied().unwrap_or(0.0);
        match self {
            Cs::Gray => {
                let g = q(at(0));
                [g, g, g]
            }
            Cs::Rgb => [q(at(0)), q(at(1)), q(at(2))],
            Cs::Cmyk => {
                let k = 1.0 - at(3).clamp(0.0, 1.0);
                [q((1.0 - at(0).clamp(0.0, 1.0)) * k), q((1.0 - at(1).clamp(0.0, 1.0)) * k), q((1.0 - at(2).clamp(0.0, 1.0)) * k)]
            }
            Cs::Indexed(base, hival, lookup) => {
                let i = (at(0).round().max(0.0) as usize).min(*hival);
                let n = base.ncomp().max(1);
                let comps: Vec<f32> = (0..n).map(|k| f32::from(lookup.get(i * n + k).copied().unwrap_or(0)) / 255.0).collect();
                // Lab-like bases are not handled; the lookup bytes are read as 0..1 components.
                base.rgb(&comps)
            }
            Cs::Tint(_) => {
                let ink = c.iter().copied().fold(0.0f32, f32::max);
                let g = q(1.0 - ink);
                [g, g, g]
            }
            Cs::Pattern => [0, 0, 0],
        }
    }
}

impl PdfFile {
    fn parse_cs(&self, o: &Obj, res: &Dict, depth: u32) -> Option<Cs> {
        if depth > 8 {
            return None;
        }
        let o = self.resolve(o);
        match &o {
            Obj::Name(n) => match n.as_str() {
                "DeviceGray" | "G" | "CalGray" => Some(Cs::Gray),
                "DeviceRGB" | "RGB" | "CalRGB" => Some(Cs::Rgb),
                "DeviceCMYK" | "CMYK" => Some(Cs::Cmyk),
                "Pattern" => Some(Cs::Pattern),
                other => {
                    let spaces = self.get(res, "ColorSpace");
                    let found = spaces.dict()?.get(other)?.clone();
                    if matches!(&found, Obj::Name(m) if m == other) {
                        return None;
                    }
                    self.parse_cs(&found, res, depth + 1)
                }
            },
            Obj::Arr(a) => {
                let kind = self.resolve(a.first()?);
                match kind.name()? {
                    "DeviceGray" | "G" | "CalGray" => Some(Cs::Gray),
                    "DeviceRGB" | "RGB" | "CalRGB" | "Lab" => Some(Cs::Rgb),
                    "DeviceCMYK" | "CMYK" => Some(Cs::Cmyk),
                    "Pattern" => Some(Cs::Pattern),
                    "ICCBased" => {
                        let s = self.resolve(a.get(1)?);
                        let n = self.get(s.dict()?, "N").int().unwrap_or(3);
                        Some(match n {
                            1 => Cs::Gray,
                            4 => Cs::Cmyk,
                            _ => Cs::Rgb,
                        })
                    }
                    "Indexed" | "I" => {
                        let base = self.parse_cs(a.get(1)?, res, depth + 1)?;
                        let hival = self.resolve(a.get(2)?).int()?.clamp(0, 255) as usize;
                        let lookup = match self.resolve(a.get(3)?) {
                            Obj::Str(s) => s,
                            Obj::Stream(s) => self.stream_data(&s).ok()?,
                            _ => return None,
                        };
                        Some(Cs::Indexed(Box::new(base), hival, lookup))
                    }
                    "Separation" => Some(Cs::Tint(1)),
                    "DeviceN" => {
                        let n = self.resolve(a.get(1)?).arr().map_or(1, Vec::len);
                        Some(Cs::Tint(n.max(1)))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- pictures

/// A decoded picture, rows from the top.
enum Pic {
    Gray { w: usize, h: usize, d: Vec<u8> },
    Rgb { w: usize, h: usize, d: Vec<u8> },
    /// A stencil: 255 where it paints in the fill colour.
    Mask { w: usize, h: usize, d: Vec<u8> },
}

impl Pic {
    fn dims(&self) -> (usize, usize) {
        match self {
            Pic::Gray { w, h, .. } | Pic::Rgb { w, h, .. } | Pic::Mask { w, h, .. } => (*w, *h),
        }
    }

    fn channels(&self) -> usize {
        if matches!(self, Pic::Rgb { .. }) {
            3
        } else {
            1
        }
    }

    fn data(&self) -> &[u8] {
        match self {
            Pic::Gray { d, .. } | Pic::Rgb { d, .. } | Pic::Mask { d, .. } => d,
        }
    }

    /// Averages blocks of pixels, for a picture drawn much smaller than it is.
    fn shrink(&self, kx: usize, ky: usize) -> Pic {
        let (w, h) = self.dims();
        let (nw, nh) = ((w / kx).max(1), (h / ky).max(1));
        let ch = self.channels();
        let d = self.data();
        let mut out = vec![0u8; nw * nh * ch];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..ch {
                    let mut sum = 0u32;
                    let mut n = 0u32;
                    for yy in y * ky..((y + 1) * ky).min(h) {
                        for xx in x * kx..((x + 1) * kx).min(w) {
                            sum += u32::from(d[(yy * w + xx) * ch + c]);
                            n += 1;
                        }
                    }
                    out[(y * nw + x) * ch + c] = (sum / n.max(1)) as u8;
                }
            }
        }
        match self {
            Pic::Gray { .. } => Pic::Gray { w: nw, h: nh, d: out },
            Pic::Rgb { .. } => Pic::Rgb { w: nw, h: nh, d: out },
            Pic::Mask { .. } => Pic::Mask { w: nw, h: nh, d: out },
        }
    }
}

/// Samples as read from a picture's data, rows each starting on a byte.
struct Samples {
    w: usize,
    h: usize,
    ncomp: usize,
    bpc: usize,
    data: Vec<u8>,
}

impl PdfFile {
    /// Makes a picture of an image dictionary and its raw data. `res` finds colour spaces named in resources.
    fn make_pic(&self, dict: &Dict, raw: &[u8], res: &Dict) -> Result<Pic, String> {
        let (mut data, info) = self.decode_filters(dict, raw)?;
        let int = |k: &str| self.get(dict, k).int();
        let is_mask = matches!(self.get(dict, "ImageMask"), Obj::Bool(true));
        let decode: Option<Vec<f64>> = self.get(dict, "Decode").arr().map(|a| a.iter().filter_map(|o| self.resolve(o).num()).collect());
        let samples = match info {
            Some(i) => {
                if i.done {
                    let (w, h) = (i.w, i.h);
                    data.resize(w * h * 3, 255);
                    return Ok(Pic::Rgb { w, h, d: data });
                }
                Samples { w: i.w, h: i.h, ncomp: i.ncomp, bpc: usize::from(i.bpc), data }
            }
            None => {
                let w = int("Width").unwrap_or(0).max(0) as usize;
                let h = int("Height").unwrap_or(0).max(0) as usize;
                let bpc = if is_mask { 1 } else { int("BitsPerComponent").unwrap_or(8) as usize };
                let ncomp = if is_mask { 1 } else { self.dict_cs(dict, res).map_or(1, |c| c.ncomp().max(1)) };
                Samples { w, h, ncomp, bpc, data }
            }
        };
        // The dictionary's size is only a hint when the picture's own data has one.
        let (w, h) = (samples.w, samples.h);
        if w == 0 || h == 0 || w.saturating_mul(h) > MAX_PIXELS || ![1, 2, 4, 8, 16].contains(&samples.bpc) {
            return Err(tr("A picture in this PDF has a size Limoniter can't use.").to_string());
        }
        let stride = (w * samples.ncomp * samples.bpc).div_ceil(8);
        let mut data = samples.data;
        data.resize(stride * h, 0xFF);
        let s = Samples { data, ..samples };

        if is_mask {
            let paint_on = decode.as_ref().is_some_and(|d| d.first().copied().unwrap_or(0.0) > 0.5);
            let mut d = vec![0u8; w * h];
            for y in 0..h {
                let row = &s.data[y * stride..(y + 1) * stride];
                for x in 0..w {
                    let bit = (row[x / 8] >> (7 - x % 8)) & 1;
                    d[y * w + x] = if (bit == 1) == paint_on { 255 } else { 0 };
                }
            }
            return Ok(Pic::Mask { w, h, d });
        }

        let cs = match self.dict_cs(dict, res) {
            Some(c) if c.ncomp() == s.ncomp && !matches!(c, Cs::Pattern) => c,
            _ => match s.ncomp {
                1 => Cs::Gray,
                4 => Cs::Cmyk,
                _ => Cs::Rgb,
            },
        };
        let max = ((1u32 << s.bpc) - 1) as f32;
        let dec = |k: usize| -> (f32, f32) {
            match &decode {
                Some(d) if d.len() >= 2 * (k + 1) => (d[2 * k] as f32, d[2 * k + 1] as f32),
                _ => {
                    if matches!(cs, Cs::Indexed(..)) {
                        (0.0, max)
                    } else {
                        (0.0, 1.0)
                    }
                }
            }
        };
        let default_decode = decode.is_none() || (0..s.ncomp).all(|k| dec(k) == if matches!(cs, Cs::Indexed(..)) { (0.0, max) } else { (0.0, 1.0) });

        if s.ncomp == 1 {
            // One sample a pixel: a table of what each value looks like.
            let (lo, hi) = dec(0);
            let entries = if s.bpc == 16 { 256 } else { 1usize << s.bpc };
            let lut: Vec<[u8; 3]> = (0..entries)
                .map(|v| {
                    let t = if s.bpc == 16 { v as f32 / 255.0 } else { v as f32 / max };
                    let x = if matches!(cs, Cs::Indexed(..)) { lo + t * max * (hi - lo) / max } else { lo + t * (hi - lo) };
                    cs.rgb(&[x])
                })
                .collect();
            let grey = lut.iter().all(|c| c[0] == c[1] && c[1] == c[2]);
            let mut out = Vec::with_capacity(w * h * if grey { 1 } else { 3 });
            for y in 0..h {
                let row = &s.data[y * stride..(y + 1) * stride];
                for x in 0..w {
                    let v = if s.bpc == 16 { usize::from(row[x * 2]) } else { get_bits(row, x, s.bpc) as usize };
                    let c = lut[v.min(entries - 1)];
                    if grey {
                        out.push(c[0]);
                    } else {
                        out.extend_from_slice(&c);
                    }
                }
            }
            return Ok(if grey { Pic::Gray { w, h, d: out } } else { Pic::Rgb { w, h, d: out } });
        }

        let mut out = Vec::with_capacity(w * h * 3);
        if s.bpc == 8 && s.ncomp == 3 && default_decode {
            for y in 0..h {
                out.extend_from_slice(&s.data[y * stride..y * stride + w * 3]);
            }
        } else {
            let mut comps = vec![0f32; s.ncomp];
            for y in 0..h {
                let row = &s.data[y * stride..(y + 1) * stride];
                for x in 0..w {
                    for (k, c) in comps.iter_mut().enumerate() {
                        let raw = if s.bpc == 16 { f32::from(row[(x * s.ncomp + k) * 2]) * 257.0 / 65535.0 } else { get_bits(row, x * s.ncomp + k, s.bpc) as f32 / max };
                        let (lo, hi) = dec(k);
                        *c = lo + raw * (hi - lo);
                    }
                    out.extend_from_slice(&cs.rgb(&comps));
                }
            }
        }
        Ok(Pic::Rgb { w, h, d: out })
    }

    fn dict_cs(&self, dict: &Dict, res: &Dict) -> Option<Cs> {
        self.parse_cs(dict.get("ColorSpace")?, res, 0)
    }
}

// ---------------------------------------------------------------- drawing

struct Raster {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

#[derive(Clone)]
struct GState {
    ctm: Mat,
    fill: [u8; 3],
    fill_cs: Rc<Cs>,
    /// The clip as a rectangle in pixels: left, top, right, bottom.
    clip: [f64; 4],
}

struct Ctx<'a> {
    file: &'a PdfFile,
    page: &'a PageInfo,
    target: Option<Raster>,
    page_matrix: Mat,
    /// For `scan_dpi`: each picture's area on the page (in points squared) and its dpi.
    measured: Vec<(f64, f64)>,
    drawn: bool,
    ops: u64,
    work: f64,
    budget: f64,
    cache: HashMap<u32, Option<Rc<Pic>>>,
}

fn expand_inline_key(k: &str) -> &str {
    match k {
        "BPC" => "BitsPerComponent",
        "CS" => "ColorSpace",
        "D" => "Decode",
        "DP" => "DecodeParms",
        "F" => "Filter",
        "H" => "Height",
        "IM" => "ImageMask",
        "W" => "Width",
        "I" => "Interpolate",
        other => other,
    }
}

impl<'a> Ctx<'a> {
    fn new(file: &'a PdfFile, page: &'a PageInfo, target: Option<Raster>) -> Ctx<'a> {
        let area = target.as_ref().map_or(0.0, |t| (t.w * t.h) as f64);
        Ctx { file, page, target, page_matrix: page_matrix(page, 1.0), measured: Vec::new(), drawn: false, ops: 0, work: 0.0, budget: area * 12.0 + 5e7, cache: HashMap::new() }
    }

    fn run_page(&mut self) -> Result<(), String> {
        let file = self.file;
        let contents = match file.get(&self.page.dict, "Contents") {
            Obj::Stream(s) => file.stream_data(&s)?,
            Obj::Arr(a) => {
                let mut all = Vec::new();
                for part in a.iter().take(10_000) {
                    if let Obj::Stream(s) = file.resolve(part) {
                        // A damaged part is skipped, so the rest of the page still draws.
                        if let Ok(d) = file.stream_data(&s) {
                            all.extend_from_slice(&d);
                            all.push(b'\n');
                        }
                        if all.len() > MAX_DECODED {
                            break;
                        }
                    }
                }
                all
            }
            _ => Vec::new(),
        };
        let res = file.resolve(&self.page.resources);
        let res = res.dict().cloned().unwrap_or_default();
        let clip = self.target.as_ref().map_or([-1e9, -1e9, 1e9, 1e9], |t| [0.0, 0.0, t.w as f64, t.h as f64]);
        let gs = GState { ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: [0, 0, 0], fill_cs: Rc::new(Cs::Gray), clip };
        self.interpret(&contents, &res, gs, 0)
    }

    /// Where a user-space rectangle falls in pixels, as a bounding box.
    fn device_box(&self, ctm: &Mat, r: [f64; 4]) -> [f64; 4] {
        let m = mul(ctm, &self.page_matrix);
        let pts = [apply(&m, r[0], r[1]), apply(&m, r[2], r[1]), apply(&m, r[2], r[3]), apply(&m, r[0], r[3])];
        let xs = pts.map(|p| p.0);
        let ys = pts.map(|p| p.1);
        [xs.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max), ys.iter().copied().fold(f64::MIN, f64::max)]
    }

    fn interpret(&mut self, content: &[u8], res: &Dict, start: GState, depth: u32) -> Result<(), String> {
        let file = self.file;
        let mut gs = start;
        let mut stack: Vec<GState> = Vec::new();
        let mut lx = Lexer::new(content, 0);
        let mut args: Vec<Obj> = Vec::new();
        // The path being built: where it reaches in pixels, and whether it is only rectangles.
        let mut path: Option<[f64; 4]> = None;
        let mut only_rects = true;
        let mut clip_next = false;
        let num = |a: &[Obj], i: usize| a.get(i).and_then(Obj::num).unwrap_or(0.0);
        loop {
            let kw = match lx.value(0, false) {
                Val::Obj(o) => {
                    if args.len() < 64 {
                        args.push(o);
                    }
                    continue;
                }
                Val::Kw(k) => k,
                Val::Close => continue,
                Val::Eof => break,
            };
            self.ops += 1;
            if self.ops > 3_000_000 || self.work > self.budget {
                break;
            }
            let add_pt = |path: &mut Option<[f64; 4]>, gs: &GState, ctx: &Ctx, x: f64, y: f64| {
                let b = ctx.device_box(&gs.ctm, [x, y, x, y]);
                *path = Some(match *path {
                    None => b,
                    Some(p) => [p[0].min(b[0]), p[1].min(b[1]), p[2].max(b[2]), p[3].max(b[3])],
                });
            };
            match kw.as_slice() {
                b"q" => {
                    if stack.len() < 256 {
                        stack.push(gs.clone());
                    }
                }
                b"Q" => {
                    if let Some(s) = stack.pop() {
                        gs = s;
                    }
                }
                b"cm" if args.len() >= 6 => {
                    let m: Mat = [num(&args, 0), num(&args, 1), num(&args, 2), num(&args, 3), num(&args, 4), num(&args, 5)];
                    gs.ctm = mul(&m, &gs.ctm);
                }
                b"g" => {
                    gs.fill_cs = Rc::new(Cs::Gray);
                    gs.fill = gs.fill_cs.rgb(&[num(&args, 0) as f32]);
                }
                b"rg" => {
                    gs.fill_cs = Rc::new(Cs::Rgb);
                    gs.fill = gs.fill_cs.rgb(&[num(&args, 0) as f32, num(&args, 1) as f32, num(&args, 2) as f32]);
                }
                b"k" => {
                    gs.fill_cs = Rc::new(Cs::Cmyk);
                    gs.fill = gs.fill_cs.rgb(&[num(&args, 0) as f32, num(&args, 1) as f32, num(&args, 2) as f32, num(&args, 3) as f32]);
                }
                b"cs" => {
                    if let Some(n) = args.first() {
                        let cs = file.parse_cs(n, res, 0).unwrap_or(Cs::Gray);
                        gs.fill = match &cs {
                            Cs::Indexed(..) => cs.rgb(&[0.0]),
                            Cs::Tint(n) => cs.rgb(&vec![1.0; *n]),
                            _ => cs.rgb(&vec![0.0; cs.ncomp()]),
                        };
                        gs.fill_cs = Rc::new(cs);
                    }
                }
                b"sc" | b"scn" => {
                    let comps: Vec<f32> = args.iter().filter_map(Obj::num).map(|v| v as f32).collect();
                    if !comps.is_empty() && !matches!(*gs.fill_cs, Cs::Pattern) {
                        gs.fill = gs.fill_cs.rgb(&comps);
                    }
                }
                b"m" | b"l" if args.len() >= 2 => {
                    only_rects = false;
                    add_pt(&mut path, &gs, self, num(&args, 0), num(&args, 1));
                }
                b"c" if args.len() >= 6 => {
                    only_rects = false;
                    for i in 0..3 {
                        add_pt(&mut path, &gs, self, num(&args, i * 2), num(&args, i * 2 + 1));
                    }
                }
                b"v" | b"y" if args.len() >= 4 => {
                    only_rects = false;
                    for i in 0..2 {
                        add_pt(&mut path, &gs, self, num(&args, i * 2), num(&args, i * 2 + 1));
                    }
                }
                b"re" if args.len() >= 4 => {
                    let (x, y, w, h) = (num(&args, 0), num(&args, 1), num(&args, 2), num(&args, 3));
                    let b = self.device_box(&gs.ctm, [x.min(x + w), y.min(y + h), x.max(x + w), y.max(y + h)]);
                    path = Some(match path {
                        None => b,
                        Some(p) => [p[0].min(b[0]), p[1].min(b[1]), p[2].max(b[2]), p[3].max(b[3])],
                    });
                }
                b"W" | b"W*" => clip_next = true,
                b"n" | b"f" | b"F" | b"f*" | b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*" => {
                    if let Some(p) = path {
                        if matches!(kw.as_slice(), b"f" | b"F" | b"f*") && only_rects {
                            self.fill_box(p, &gs);
                        }
                        if clip_next {
                            gs.clip = [gs.clip[0].max(p[0]), gs.clip[1].max(p[1]), gs.clip[2].min(p[2]), gs.clip[3].min(p[3])];
                        }
                    }
                    path = None;
                    only_rects = true;
                    clip_next = false;
                }
                b"Do" => {
                    if let Some(name) = args.first().and_then(Obj::name) {
                        self.do_xobject(name, res, &gs, depth)?;
                    }
                }
                b"BI" => {
                    let mut dict = Dict::new();
                    loop {
                        match lx.value(0, false) {
                            Val::Obj(Obj::Name(k)) => {
                                if let Val::Obj(v) = lx.value(0, false) {
                                    dict.insert(expand_inline_key(&k).to_string(), v);
                                }
                            }
                            Val::Kw(k) if k == b"ID" => break,
                            Val::Eof => break,
                            _ => {}
                        }
                    }
                    // One whitespace byte follows ID, then the data up to "EI".
                    if lx.peek().is_some_and(is_ws) {
                        lx.pos += 1;
                    }
                    let data_start = lx.pos;
                    let data_end = inline_end(content, data_start, &dict, file);
                    lx.pos = data_end;
                    // Skip the "EI".
                    lx.skip_ws();
                    if lx.starts_with(b"EI") {
                        lx.pos += 2;
                    }
                    let raw = &content[data_start..data_end.min(content.len())];
                    self.draw_image_dict(None, &dict, raw, res, &gs);
                }
                _ => {}
            }
            args.clear();
        }
        Ok(())
    }

    fn do_xobject(&mut self, name: &str, res: &Dict, gs: &GState, depth: u32) -> Result<(), String> {
        let file = self.file;
        let xobjects = file.get(res, "XObject");
        let Some(entry) = xobjects.dict().and_then(|d| d.get(name)) else { return Ok(()) };
        let num = if let Obj::Ref(n, _) = entry { Some(*n) } else { None };
        let Obj::Stream(s) = file.resolve(entry) else { return Ok(()) };
        match file.get(&s.dict, "Subtype").name() {
            Some("Image") => {
                self.draw_image_stream(num, &s, res, gs);
            }
            Some("Form") => {
                if depth >= 8 {
                    return Ok(());
                }
                let mut g = gs.clone();
                if let Some(m) = file.get(&s.dict, "Matrix").arr().map(|a| a.iter().filter_map(|o| file.resolve(o).num()).collect::<Vec<_>>()).filter(|v| v.len() == 6) {
                    g.ctm = mul(&[m[0], m[1], m[2], m[3], m[4], m[5]], &g.ctm);
                }
                if let Some(b) = s.dict.get("BBox").and_then(|o| file.rect(o)) {
                    let d = self.device_box(&g.ctm, b);
                    g.clip = [g.clip[0].max(d[0]), g.clip[1].max(d[1]), g.clip[2].min(d[2]), g.clip[3].min(d[3])];
                }
                let own = file.get(&s.dict, "Resources");
                let res2 = own.dict().cloned().unwrap_or_else(|| res.clone());
                let content = file.stream_data(&s)?;
                self.interpret(&content, &res2, g, depth + 1)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn draw_image_stream(&mut self, num: Option<u32>, s: &Stream, res: &Dict, gs: &GState) {
        let raw = self.file.raw(s);
        self.draw_image_dict(num, &s.dict, raw, res, gs);
    }

    fn draw_image_dict(&mut self, num: Option<u32>, dict: &Dict, raw: &[u8], res: &Dict, gs: &GState) {
        let file = self.file;
        if self.target.is_none() {
            // Only measuring: the size on the page and the size in dots.
            let wpx = file.get(dict, "Width").int().unwrap_or(0) as f64;
            let m = &gs.ctm;
            let (wpt, hpt) = (m[0].hypot(m[1]), m[2].hypot(m[3]));
            if wpx > 0.0 && wpt > 0.0 && hpt > 0.0 {
                self.measured.push((wpt * hpt, wpx / wpt * 72.0));
            }
            return;
        }
        self.drawn = true;
        let pic = match num.and_then(|n| self.cache.get(&n).cloned()) {
            Some(p) => p,
            None => {
                let made = file.make_pic(dict, raw, res).ok().map(Rc::new);
                if let Some(n) = num {
                    self.cache.insert(n, made.clone());
                }
                made
            }
        };
        if let Some(p) = pic {
            self.paint(&p, gs);
        }
    }

    fn fill_box(&mut self, b: [f64; 4], gs: &GState) {
        let Some(t) = self.target.as_mut() else { return };
        let (x0, x1) = (b[0].max(gs.clip[0]), b[2].min(gs.clip[2]));
        let (y0, y1) = (b[1].max(gs.clip[1]), b[3].min(gs.clip[3]));
        let px = |v: f64, max: usize| ((v - 0.5).ceil().max(0.0) as usize).min(max);
        let (xa, xb, ya, yb) = (px(x0, t.w), px(x1, t.w), px(y0, t.h), px(y1, t.h));
        for y in ya..yb {
            for x in xa..xb {
                let o = (y * t.w + x) * 3;
                t.data[o..o + 3].copy_from_slice(&gs.fill);
            }
        }
        self.work += ((xb.saturating_sub(xa)) * (yb.saturating_sub(ya))) as f64;
    }

    /// Draws a picture into the unit square of the current transform, sampling it bilinearly.
    fn paint(&mut self, pic: &Pic, gs: &GState) {
        let Some(t) = self.target.as_mut() else { return };
        let m = mul(&gs.ctm, &self.page_matrix);
        let Some(inv) = invert(&m) else { return };
        let corners = [apply(&m, 0.0, 0.0), apply(&m, 1.0, 0.0), apply(&m, 1.0, 1.0), apply(&m, 0.0, 1.0)];
        let xs = corners.map(|p| p.0);
        let ys = corners.map(|p| p.1);
        let min = |v: &[f64; 4]| v.iter().copied().fold(f64::MAX, f64::min);
        let max = |v: &[f64; 4]| v.iter().copied().fold(f64::MIN, f64::max);
        let (bx0, bx1) = (min(&xs).max(gs.clip[0]).max(0.0), max(&xs).min(gs.clip[2]).min(t.w as f64));
        let (by0, by1) = (min(&ys).max(gs.clip[1]).max(0.0), max(&ys).min(gs.clip[3]).min(t.h as f64));
        if !(bx1 > bx0 && by1 > by0) {
            return;
        }
        let (xa, xb) = ((bx0 - 0.5).ceil().max(0.0) as usize, (bx1 - 0.5).ceil().max(0.0) as usize);
        let (ya, yb) = ((by0 - 0.5).ceil().max(0.0) as usize, (by1 - 0.5).ceil().max(0.0) as usize);
        let (xb, yb) = (xb.min(t.w), yb.min(t.h));
        if xb <= xa || yb <= ya {
            return;
        }
        self.work += ((xb - xa) * (yb - ya)) as f64;
        // A picture far bigger than where it lands is averaged down first, so no detail is skipped over.
        let (w, h) = pic.dims();
        let dev_w = m[0].hypot(m[1]).max(1e-9);
        let dev_h = m[2].hypot(m[3]).max(1e-9);
        let (kx, ky) = (((w as f64 / dev_w).floor() as usize).clamp(1, 32), ((h as f64 / dev_h).floor() as usize).clamp(1, 32));
        let shrunk;
        let pic = if kx >= 2 || ky >= 2 {
            shrunk = pic.shrink(kx, ky);
            &shrunk
        } else {
            pic
        };
        let (w, h) = pic.dims();
        let ch = pic.channels();
        let d = pic.data();
        let is_mask = matches!(pic, Pic::Mask { .. });
        let (fw, fh) = (w as f64, h as f64);
        for y in ya..yb {
            for x in xa..xb {
                let (u, v) = apply(&inv, x as f64 + 0.5, y as f64 + 0.5);
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let sx = (u * fw - 0.5).clamp(0.0, fw - 1.0);
                let sy = ((1.0 - v) * fh - 0.5).clamp(0.0, fh - 1.0);
                let (x0, y0) = (sx as usize, sy as usize);
                let (fx, fy) = ((sx - x0 as f64) as f32, (sy - y0 as f64) as f32);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                let mut px = [0f32; 3];
                for (c, slot) in px.iter_mut().enumerate().take(ch) {
                    let at = |xx: usize, yy: usize| f32::from(d[(yy * w + xx) * ch + c]);
                    *slot = if fx < 0.004 && fy < 0.004 {
                        at(x0, y0)
                    } else {
                        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
                        let bot = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
                        top * (1.0 - fy) + bot * fy
                    };
                }
                let o = (y * t.w + x) * 3;
                if is_mask {
                    let a = px[0] / 255.0;
                    for c in 0..3 {
                        let old = f32::from(t.data[o + c]);
                        t.data[o + c] = (old + (f32::from(gs.fill[c]) - old) * a + 0.5) as u8;
                    }
                } else if ch == 1 {
                    let g = (px[0] + 0.5) as u8;
                    t.data[o..o + 3].copy_from_slice(&[g, g, g]);
                } else {
                    for c in 0..3 {
                        t.data[o + c] = (px[c] + 0.5) as u8;
                    }
                }
            }
        }
    }
}

/// Where an inline picture's data ends (and "EI" begins).
fn inline_end(content: &[u8], start: usize, dict: &Dict, file: &PdfFile) -> usize {
    let has_filter = dict.contains_key("Filter");
    if !has_filter {
        let get = |k: &str| dict.get(k).and_then(Obj::int).unwrap_or(0).max(0) as usize;
        let (w, h) = (get("Width"), get("Height"));
        let mask = matches!(dict.get("ImageMask"), Some(Obj::Bool(true)));
        let bpc = if mask { 1 } else { get("BitsPerComponent").max(1) };
        let ncomp = if mask { 1 } else { file.parse_cs(dict.get("ColorSpace").unwrap_or(&Obj::Null), &Dict::new(), 0).map_or(1, |c| c.ncomp().max(1)) };
        let len = (w.saturating_mul(ncomp).saturating_mul(bpc)).div_ceil(8).saturating_mul(h);
        if w > 0 && h > 0 && start.saturating_add(len) <= content.len() {
            return start + len;
        }
    }
    let mut i = start;
    while let Some(p) = find(content, b"EI", i) {
        let before_ok = p == start || is_ws(content[p - 1]);
        let after_ok = content.get(p + 2).is_none_or(|&b| is_ws(b));
        if before_ok && after_ok {
            return p.saturating_sub(usize::from(p > start));
        }
        i = p + 2;
    }
    content.len()
}

#[cfg(test)]
#[path = "pdf_read_tests.rs"]
mod tests;

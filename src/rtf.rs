//! RTF, read as a word processor reads it, without ever moving the file's own text. The text is a list of characters;
//! this reads it into tokens (groups, control words, text), works out what each stretch of text looks like, and makes
//! the paragraphs, list items, table rows and pictures that `rich_view` draws. Every run of every paragraph knows the
//! characters of the file it came from, so a click, the caret and a selection all land on the file's own text, and
//! every edit made is an edit of those characters where it happens (`rtf_edit`). What isn't understood (a destination
//! this doesn't know, a control word, a style sheet) is kept and stepped over: it is never drawn and never lost.

use crate::rich_view::{Conceal, Face, Look, ParaStyle, RichBlock, Run, TextAlign};
use eframe::egui::Color32;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

/// How many twips (a twentieth of a point) are a screen pixel: a screen is taken to be 96 to the inch, and an inch
/// is 1440 twips.
pub const TWIPS_PER_PIXEL: f32 = 15.0;
/// The text size when nothing says: 12 points.
pub const DEFAULT_HALF_POINTS: i32 = 24;

// ---------------------------------------------------------------------------------------------------------------
// Tokens

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    Open,
    Close,
    /// A control word with its number, if it has one. The one space that may end it is part of it.
    Word(String, Option<i32>),
    /// `\'hh`.
    Hex(u8),
    /// An escaped symbol: `\\`, `\{`, `\}`, `\~`, `\_`, `\-`, `\|`, `\:`.
    Symbol(char),
    /// `\*`.
    Star,
    Text,
    /// A line break in the file, which means nothing to RTF.
    Newline,
    /// What follows `\bin`: raw characters to be stepped over.
    Binary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    pub start: usize,
    pub end: usize,
}

fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

/// Cuts the text into tokens. Together they cover every character, once.
pub fn tokenize(chars: &[char]) -> Vec<Token> {
    let mut tokens = Vec::with_capacity(chars.len() / 4 + 8);
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        let c = chars[at];
        match c {
            '{' => {
                at += 1;
                tokens.push(Token { tok: Tok::Open, start, end: at });
            }
            '}' => {
                at += 1;
                tokens.push(Token { tok: Tok::Close, start, end: at });
            }
            '\r' | '\n' => {
                while at < chars.len() && matches!(chars[at], '\r' | '\n') {
                    at += 1;
                }
                tokens.push(Token { tok: Tok::Newline, start, end: at });
            }
            '\\' => {
                at += 1;
                let Some(&next) = chars.get(at) else {
                    tokens.push(Token { tok: Tok::Symbol('\\'), start, end: at });
                    continue;
                };
                if next.is_ascii_alphabetic() {
                    let name_start = at;
                    while at < chars.len() && chars[at].is_ascii_alphabetic() {
                        at += 1;
                    }
                    let name: String = chars[name_start..at].iter().collect();
                    let mut number = None;
                    let digits = at;
                    if chars.get(at) == Some(&'-') && chars.get(at + 1).is_some_and(char::is_ascii_digit) {
                        at += 1;
                    }
                    while at < chars.len() && chars[at].is_ascii_digit() {
                        at += 1;
                    }
                    if at > digits {
                        let text: String = chars[digits..at].iter().collect();
                        number = text.parse::<i64>().ok().map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
                    }
                    if chars.get(at) == Some(&' ') {
                        at += 1;
                    }
                    let binary = name == "bin" && number.is_some_and(|n| n > 0);
                    tokens.push(Token { tok: Tok::Word(name, number), start, end: at });
                    if binary {
                        let count = number.unwrap_or(0) as usize;
                        let end = (at + count).min(chars.len());
                        if end > at {
                            tokens.push(Token { tok: Tok::Binary, start: at, end });
                            at = end;
                        }
                    }
                } else if next == '\'' && chars.get(at + 1).is_some_and(|c| is_hex(*c)) && chars.get(at + 2).is_some_and(|c| is_hex(*c)) {
                    let byte = u8::from_str_radix(&chars[at + 1..at + 3].iter().collect::<String>(), 16).unwrap_or(b'?');
                    at += 3;
                    tokens.push(Token { tok: Tok::Hex(byte), start, end: at });
                } else if next == '*' {
                    at += 1;
                    tokens.push(Token { tok: Tok::Star, start, end: at });
                } else if next == '\r' || next == '\n' {
                    // A backslash at the end of a line is a paragraph end.
                    at += 1;
                    if next == '\r' && chars.get(at) == Some(&'\n') {
                        at += 1;
                    }
                    tokens.push(Token { tok: Tok::Word("par".into(), None), start, end: at });
                } else {
                    at += 1;
                    tokens.push(Token { tok: Tok::Symbol(next), start, end: at });
                }
            }
            _ => {
                while at < chars.len() && !matches!(chars[at], '{' | '}' | '\\' | '\r' | '\n') {
                    at += 1;
                }
                tokens.push(Token { tok: Tok::Text, start, end: at });
            }
        }
    }
    tokens
}

// ---------------------------------------------------------------------------------------------------------------
// What text and paragraphs look like

/// How characters look at a place in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CharFmt {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// `\v`: not shown.
    pub hidden: bool,
    pub font: i32,
    /// In half points.
    pub size: i32,
    /// An index into the colour table; 0 is automatic.
    pub fg: i32,
    pub bg: i32,
    pub script: i8,
}

impl CharFmt {
    pub fn plain(font: i32) -> Self {
        Self { bold: false, italic: false, underline: false, strike: false, hidden: false, font, size: DEFAULT_HALF_POINTS, fg: 0, bg: 0, script: 0 }
    }
}

/// How a paragraph lies, in twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct ParaFmt {
    /// 0 left, 1 centre, 2 right, 3 justified.
    pub align: u8,
    pub left: i32,
    pub right: i32,
    pub first: i32,
    pub before: i32,
    pub after: i32,
    /// The line spacing, if it's a multiple of single (240 is single); 0 otherwise.
    pub line: i32,
    pub in_table: bool,
    pub list: i32,
}

impl ParaFmt {
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontInfo {
    pub name: String,
    pub face: Face,
    pub charset: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blip {
    Png,
    Jpeg,
    /// A format that isn't drawn here (a metafile, a device-independent bitmap).
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictInfo {
    pub blip: Blip,
    /// The size the picture is to be shown at, in twips (0 if not said), and the scales as percent.
    pub width_goal: i32,
    pub height_goal: i32,
    pub scale_x: i32,
    pub scale_y: i32,
    /// The characters of the data, from the first to past the last, and whether they're raw (`\bin`) and not hex.
    pub data: (usize, usize),
    pub binary: bool,
    /// Stands for the data, so a picture is made only once.
    pub key: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Open,
    Close,
    /// A control word, a line break or anything else that is kept and not drawn.
    Hidden,
    /// Text, one run.
    Text,
    /// A character made by an escape (`\'e9`, `\u233?`, `\\`, `\{`) or a control word (`\emdash`, `\tab`, `\line`),
    /// drawn as this and stepped over whole.
    Char(String),
    /// The end of a paragraph, of a cell, and of a row.
    Par,
    Cell,
    Row,
    Picture(PictInfo),
    /// A list item's mark (`\pntext`, `\listtext`): its text, drawn in the margin.
    Marker(String),
}

/// A stretch of the file that means something to the drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Atom {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    pub fmt: CharFmt,
    pub para: ParaFmt,
    /// The word, for control words (the same as the token's).
    pub word: Option<(String, Option<i32>)>,
}

impl Atom {
    /// Whether it's shown as part of the text.
    pub fn visible(&self) -> bool {
        match self.kind {
            Kind::Text | Kind::Char(_) => !self.fmt.hidden,
            Kind::Picture(_) => true,
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dest {
    Normal,
    FontTable,
    ColourTable,
    Picture,
    Marker,
}

#[derive(Clone)]
struct State {
    fmt: CharFmt,
    para: ParaFmt,
    dest: Dest,
    skip: bool,
    first: bool,
    /// How many characters follow a `\u` escape that is its fallback for readers without Unicode.
    uc: i32,
    /// The atom the group's destination began at, for those that become one atom.
    began: usize,
    /// Whether this group is the one the destination began in (and not a group inside it).
    owns: bool,
}

const SKIPPED: &[&str] = &[
    "stylesheet", "info", "header", "headerl", "headerr", "headerf", "footer", "footerl", "footerr", "footerf", "footnote", "pn", "pnseclvl", "listtable", "listoverridetable", "rsidtbl", "generator",
    "xmlnstbl", "fldinst", "bkmkstart", "bkmkend", "latentstyles", "datastore", "themedata", "colorschememapping", "private", "filetbl", "revtbl", "upr", "ud", "nonshppict", "object", "pgptbl", "mmathPr",
    "template", "defchp", "defpap", "wgrffmtfilter", "userprops", "falt", "panose", "fname", "fontemb", "fontfile", "annotation", "atnid", "atnauthor", "atntime", "atnref", "comment", "ftnsep", "ftnsepc",
    "aftnsep", "aftnsepc", "pnseclvl", "txfieldtext", "formfield", "background", "shpinst", "sp", "sn", "sv", "protusertbl", "revtbl", "factoidname", "oleclsid",
];

/// A character as a number (the part of a `\u` escape or a symbol).
fn symbol_char(c: char) -> Option<&'static str> {
    Some(match c {
        '\\' => "\\",
        '{' => "{",
        '}' => "}",
        '~' => "\u{a0}",
        '_' => "\u{2011}",
        _ => return None,
    })
}

fn word_char(name: &str) -> Option<&'static str> {
    Some(match name {
        "emdash" => "\u{2014}",
        "endash" => "\u{2013}",
        "emspace" => "\u{2003}",
        "enspace" => "\u{2002}",
        "qmspace" => "\u{2005}",
        "bullet" => "\u{2022}",
        "lquote" => "\u{2018}",
        "rquote" => "\u{2019}",
        "ldblquote" => "\u{201c}",
        "rdblquote" => "\u{201d}",
        "line" => "\n",
        "tab" => "\t",
        _ => return None,
    })
}

/// The character set to read `\'hh` in, for a code page: only single-byte ones can be read from one byte.
pub fn encoding_for(codepage: i32) -> &'static encoding_rs::Encoding {
    match codepage {
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        1258 => encoding_rs::WINDOWS_1258,
        874 => encoding_rs::WINDOWS_874,
        10000 => encoding_rs::MACINTOSH,
        _ => encoding_rs::WINDOWS_1252,
    }
}

/// The code page a font's character set means.
fn charset_codepage(charset: i32) -> Option<i32> {
    Some(match charset {
        0 => 1252,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        77 => 10000,
        _ => return None,
    })
}

/// An RTF file read. Nothing in it is a copy of the file's text but what drawing needs.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub chars: Vec<char>,
    pub atoms: Vec<Atom>,
    pub fonts: BTreeMap<i32, FontInfo>,
    /// The colour table: entry 0 is automatic.
    pub colours: Vec<Option<(u8, u8, u8)>>,
    pub codepage: i32,
    pub default_font: i32,
    /// Where a new font goes (just before the font table's closing brace), and where a new colour does.
    pub font_table_end: Option<usize>,
    pub colour_table_end: Option<usize>,
    /// Where the table of fonts would go if there isn't one: just after the header words.
    pub header_end: usize,
    #[allow(dead_code)]
    pub is_rtf: bool,
    pub items: Vec<Item>,
    /// Every paragraph, picture and table cell paragraph in the order of the file, by where it starts.
    pub order: Vec<(usize, At)>,
}

/// One paragraph (or picture), with what it is and where it came from.
#[derive(Clone, Debug)]
pub struct Unit {
    /// The first character of it, and the end of its content (where the `\par` or `\cell` starts), and the end of that.
    pub start: usize,
    pub end: usize,
    pub term_end: usize,
    pub block: RichBlock,
    /// How each run of the block looks in the file's terms (hidden runs have the plain look).
    #[allow(dead_code)]
    pub fmts: Vec<CharFmt>,
    pub para: ParaFmt,
    /// The format the paragraph's mark has.
    #[allow(dead_code)]
    pub mark: CharFmt,
    /// Whether it has its own `\pard`, and where its layout words go.
    pub has_pard: bool,
    pub ctrl_at: usize,
    /// The list mark at its start: where it is in the file (with the group that says how to draw it, if any) and what it says.
    pub marker: Option<MarkerInfo>,
    pub picture: Option<PictInfo>,
    /// Which paragraph of its terminator it is. A paragraph ends with `\par`, `\cell` or the end of the file.
    pub ended_by: End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerInfo {
    pub range: (usize, usize),
    pub text: String,
    pub numbered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Par,
    Cell,
    File,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub units: Vec<Unit>,
    /// The cell's left and right edge, in twips from the row's left.
    pub left: i32,
    pub right: i32,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    #[allow(dead_code)]
    pub start: usize,
    #[allow(dead_code)]
    pub end: usize,
    /// The end of `\row`, or where it would be.
    pub row_end: usize,
    pub edges: Vec<i32>,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Item {
    Para(Unit),
    Row(Row),
}

/// A place in the document's paragraphs: the item, and for a table row the cell and the paragraph in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct At {
    pub item: usize,
    pub cell: usize,
    pub unit: usize,
}

pub(crate) fn hash_of<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Reads the text of an RTF file.
pub fn parse(chars: Vec<char>) -> Doc {
    let tokens = tokenize(&chars);
    let is_rtf = tokens.first().is_some_and(|t| t.tok == Tok::Open) && matches!(tokens.get(1), Some(Token { tok: Tok::Word(name, _), .. }) if name == "rtf");
    let mut doc = Doc { chars, codepage: 1252, is_rtf, ..Doc::default() };
    let mut stack: Vec<State> = vec![State { fmt: CharFmt::plain(0), para: ParaFmt::default(), dest: Dest::Normal, skip: false, first: false, uc: 1, began: 0, owns: false }];
    let mut atoms: Vec<Atom> = Vec::with_capacity(tokens.len());
    let mut pending_skip = 0;
    let mut font_entry: Option<(i32, FontInfo)> = None;
    let mut colour_entry: (Option<u8>, Option<u8>, Option<u8>, bool) = (None, None, None, false);
    let mut marker_text = String::new();
    let mut picture = PictScratch::default();
    let mut high_surrogate: Option<u32> = None;

    macro_rules! emit {
        ($token:expr, $kind:expr) => {{
            let st = stack.last().unwrap();
            atoms.push(Atom { start: $token.start, end: $token.end, kind: $kind, fmt: st.fmt, para: st.para, word: None });
        }};
    }

    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        index += 1;
        let top = stack.last().unwrap().clone();
        match &token.tok {
            Tok::Open => {
                let mut next = top.clone();
                next.first = true;
                next.owns = false;
                next.began = atoms.len();
                stack.push(next);
                emit!(token, Kind::Open);
            }
            Tok::Close => {
                let finished = stack.len() > 1;
                let closed = if finished { stack.pop() } else { None };
                if let Some(closed) = closed {
                    match closed.dest {
                        Dest::Picture if closed.owns => {
                            let first = atoms.get(closed.began).map_or(token.start, |a| a.start);
                            let info = picture.finish(&doc.chars, first);
                            atoms.truncate(closed.began);
                            let st = stack.last().unwrap();
                            atoms.push(Atom { start: first, end: token.end, kind: Kind::Picture(info), fmt: st.fmt, para: st.para, word: None });
                            picture = PictScratch::default();
                        }
                        Dest::Marker if closed.owns => {
                            let first = atoms.get(closed.began).map_or(token.start, |a| a.start);
                            atoms.truncate(closed.began);
                            let st = stack.last().unwrap();
                            atoms.push(Atom { start: first, end: token.end, kind: Kind::Marker(std::mem::take(&mut marker_text)), fmt: st.fmt, para: st.para, word: None });
                        }
                        Dest::FontTable => {
                            if let Some((number, info)) = font_entry.take() {
                                doc.fonts.insert(number, info);
                            }
                            if closed.owns {
                                doc.font_table_end = Some(token.start);
                            }
                            emit!(token, Kind::Close);
                        }
                        Dest::ColourTable => {
                            if closed.owns {
                                doc.colour_table_end = Some(token.start);
                            }
                            emit!(token, Kind::Close);
                        }
                        _ => emit!(token, Kind::Close),
                    }
                } else {
                    emit!(token, Kind::Hidden);
                }
            }
            Tok::Newline => emit!(token, Kind::Hidden),
            Tok::Binary => {
                if top.dest == Dest::Picture {
                    picture.binary = Some((token.start, token.end));
                }
                emit!(token, Kind::Hidden);
            }
            Tok::Star => {
                if top.first {
                    let st = stack.last_mut().unwrap();
                    st.skip = true;
                }
                emit!(token, Kind::Hidden);
            }
            Tok::Symbol(c) => {
                let top_ref = stack.last_mut().unwrap();
                top_ref.first = false;
                match symbol_char(*c) {
                    Some(text) if !top.skip => {
                        if top.dest == Dest::Marker {
                            marker_text.push_str(text);
                        }
                        emit!(token, Kind::Char(text.to_string()));
                    }
                    _ => emit!(token, Kind::Hidden),
                }
                if pending_skip > 0 {
                    pending_skip -= 1;
                }
            }
            Tok::Hex(byte) => {
                stack.last_mut().unwrap().first = false;
                if pending_skip > 0 {
                    pending_skip -= 1;
                    extend_or_hide(&mut atoms, token, &stack);
                    continue;
                }
                if top.skip || top.dest == Dest::ColourTable || top.dest == Dest::Picture {
                    emit!(token, Kind::Hidden);
                    continue;
                }
                let character = decode_byte(&doc, top.fmt.font, *byte);
                if top.dest == Dest::Marker {
                    marker_text.push_str(&character);
                }
                if top.dest == Dest::FontTable {
                    if let Some((_, info)) = font_entry.as_mut() {
                        info.name.push_str(&character);
                    }
                    emit!(token, Kind::Hidden);
                    continue;
                }
                emit!(token, Kind::Char(character));
            }
            Tok::Text => {
                stack.last_mut().unwrap().first = false;
                let mut from = token.start;
                let mut hidden_prefix = None;
                if pending_skip > 0 {
                    let take = (pending_skip as usize).min(token.end - token.start);
                    pending_skip -= take as i32;
                    hidden_prefix = Some(Token { tok: Tok::Text, start: token.start, end: token.start + take });
                    from += take;
                }
                if let Some(prefix) = &hidden_prefix {
                    extend_or_hide(&mut atoms, prefix, &stack);
                }
                if from >= token.end {
                    continue;
                }
                let rest = Token { tok: Tok::Text, start: from, end: token.end };
                match top.dest {
                    Dest::FontTable => {
                        let text: String = doc.chars[rest.start..rest.end].iter().collect();
                        for (n, part) in text.split(';').enumerate() {
                            if n > 0
                                && let Some((number, mut info)) = font_entry.take()
                            {
                                info.name = info.name.trim().to_string();
                                if info.face == Face::Sans {
                                    info.face = face_by_name(&info.name, info.face);
                                }
                                doc.fonts.insert(number, info);
                            }
                            if let Some((_, info)) = font_entry.as_mut() {
                                info.name.push_str(part);
                            }
                        }
                        emit!(rest, Kind::Hidden);
                    }
                    Dest::ColourTable => {
                        let text: String = doc.chars[rest.start..rest.end].iter().collect();
                        for _ in text.matches(';') {
                            let entry = if colour_entry.3 { Some((colour_entry.0.unwrap_or(0), colour_entry.1.unwrap_or(0), colour_entry.2.unwrap_or(0))) } else { None };
                            doc.colours.push(entry);
                            colour_entry = (None, None, None, false);
                        }
                        emit!(rest, Kind::Hidden);
                    }
                    Dest::Picture => {
                        picture.hex_text(&rest);
                        emit!(rest, Kind::Hidden);
                    }
                    Dest::Marker => {
                        let text: String = doc.chars[rest.start..rest.end].iter().collect();
                        marker_text.push_str(&text);
                        emit!(rest, Kind::Hidden);
                    }
                    Dest::Normal if !top.skip => {
                        emit!(rest, Kind::Text);
                    }
                    _ => emit!(rest, Kind::Hidden),
                }
            }
            Tok::Word(name, number) => {
                let number = *number;
                // The first word of a group may say what the group is for.
                if top.first {
                    let st = stack.last_mut().unwrap();
                    match name.as_str() {
                        "fonttbl" => {
                            st.dest = Dest::FontTable;
                            st.owns = true;
                        }
                        "colortbl" => {
                            st.dest = Dest::ColourTable;
                            st.owns = true;
                        }
                        "pict" => {
                            st.dest = Dest::Picture;
                            st.owns = true;
                            st.skip = false;
                            picture = PictScratch::default();
                        }
                        "pntext" | "listtext" => {
                            st.dest = Dest::Marker;
                            st.owns = true;
                            marker_text.clear();
                        }
                        "shppict" | "result" | "fldrslt" => st.skip = false,
                        n if SKIPPED.contains(&n) => st.skip = true,
                        _ => {}
                    }
                    st.first = false;
                }
                let st_dest = stack.last().unwrap().dest;
                let mut kind = Kind::Hidden;
                let n = name.as_str();
                let skip = stack.last().unwrap().skip;
                match st_dest {
                    Dest::FontTable => {
                        match n {
                            "f" => {
                                if let Some((number_old, info)) = font_entry.take() {
                                    doc.fonts.insert(number_old, info);
                                }
                                font_entry = Some((number.unwrap_or(0), FontInfo { name: String::new(), face: Face::Sans, charset: 0 }));
                            }
                            "fnil" | "fswiss" => set_face(&mut font_entry, Face::Sans),
                            "froman" => set_face(&mut font_entry, Face::Serif),
                            "fmodern" => set_face(&mut font_entry, Face::Fixed),
                            "fcharset" => {
                                if let Some((_, info)) = font_entry.as_mut() {
                                    info.charset = number.unwrap_or(0);
                                }
                            }
                            _ => {}
                        }
                    }
                    Dest::ColourTable => {
                        match n {
                            "red" => {
                                colour_entry.0 = Some(number.unwrap_or(0).clamp(0, 255) as u8);
                                colour_entry.3 = true;
                            }
                            "green" => {
                                colour_entry.1 = Some(number.unwrap_or(0).clamp(0, 255) as u8);
                                colour_entry.3 = true;
                            }
                            "blue" => {
                                colour_entry.2 = Some(number.unwrap_or(0).clamp(0, 255) as u8);
                                colour_entry.3 = true;
                            }
                            _ => {}
                        }
                    }
                    Dest::Picture => picture.word(n, number),
                    _ if skip => {}
                    _ => {
                        let st = stack.last_mut().unwrap();
                        match n {
                            "par" => kind = Kind::Par,
                            "cell" | "nestcell" => kind = Kind::Cell,
                            "row" | "nestrow" => kind = Kind::Row,
                            "u" => {
                                let value = number.unwrap_or(0);
                                let code = if value < 0 { (value + 65536) as u32 } else { value as u32 };
                                pending_skip = st.uc.max(0);
                                // The second half of a pair of surrogates joins the first, which is the atom before.
                                if (0xDC00..0xE000).contains(&code)
                                    && let Some(high) = high_surrogate.take()
                                    && let Some(last) = atoms.last_mut()
                                    && last.end == token.start
                                    && last.word.as_ref().is_some_and(|(name, _)| name == "u")
                                {
                                    let both = 0x10000 + ((high - 0xD800) << 10) + (code - 0xDC00);
                                    last.end = token.end;
                                    last.kind = Kind::Char(char::from_u32(both).map(String::from).unwrap_or_default());
                                    continue;
                                }
                                high_surrogate = (0xD800..0xDC00).contains(&code).then_some(code);
                                let shown = char::from_u32(code).map_or_else(|| "\u{fffd}".to_string(), |c| c.to_string());
                                if st_dest == Dest::Marker {
                                    marker_text.push_str(&shown);
                                }
                                kind = Kind::Char(shown);
                            }
                            "uc" => st.uc = number.unwrap_or(1),
                            "ansicpg" => doc.codepage = number.unwrap_or(1252),
                            "deff" => {
                                doc.default_font = number.unwrap_or(0);
                                st.fmt.font = doc.default_font;
                            }
                            "pard" => st.para = ParaFmt::default(),
                            "plain" => st.fmt = CharFmt::plain(doc.default_font),
                            "b" => st.fmt.bold = number != Some(0),
                            "i" => st.fmt.italic = number != Some(0),
                            "ul" | "uld" | "uldb" | "ulw" | "ulth" | "uldash" | "uldashd" | "uldashdd" | "ulwave" | "ulhwave" | "ululdbwave" => st.fmt.underline = number != Some(0),
                            "ulnone" => st.fmt.underline = false,
                            "strike" | "striked" => st.fmt.strike = number != Some(0),
                            "v" => st.fmt.hidden = number != Some(0),
                            "f" => st.fmt.font = number.unwrap_or(0),
                            "fs" => st.fmt.size = number.unwrap_or(DEFAULT_HALF_POINTS).max(1),
                            "cf" => st.fmt.fg = number.unwrap_or(0),
                            "highlight" => st.fmt.bg = number.unwrap_or(0),
                            "super" => st.fmt.script = 1,
                            "sub" => st.fmt.script = -1,
                            "nosupersub" => st.fmt.script = 0,
                            "up" => st.fmt.script = if number.unwrap_or(6) > 0 { 1 } else { 0 },
                            "dn" => st.fmt.script = if number.unwrap_or(6) > 0 { -1 } else { 0 },
                            "ql" => st.para.align = 0,
                            "qc" => st.para.align = 1,
                            "qr" => st.para.align = 2,
                            "qj" => st.para.align = 3,
                            "li" | "lin" => st.para.left = number.unwrap_or(0),
                            "ri" | "rin" => st.para.right = number.unwrap_or(0),
                            "fi" => st.para.first = number.unwrap_or(0),
                            "sb" => st.para.before = number.unwrap_or(0),
                            "sa" => st.para.after = number.unwrap_or(0),
                            "sl" => st.para.line = number.unwrap_or(0).max(0),
                            "slmult" => {
                                if number == Some(0) {
                                    st.para.line = 0;
                                }
                            }
                            "intbl" => st.para.in_table = true,
                            "ls" => st.para.list = number.unwrap_or(0),
                            _ => {
                                if let Some(text) = word_char(n) {
                                    kind = Kind::Char(text.to_string());
                                    if n == "tab" && st_dest == Dest::Marker {
                                        kind = Kind::Hidden;
                                    }
                                }
                            }
                        }
                        if n != "u" {
                            high_surrogate = None;
                        }
                    }
                }
                if kind == Kind::Hidden && n == "slmult" {
                    // `\sl` with `\slmult1` is a multiple: 240 is single.
                }
                let st = stack.last().unwrap();
                atoms.push(Atom { start: token.start, end: token.end, kind, fmt: st.fmt, para: st.para, word: Some((n.to_string(), number)) });
            }
        }
    }
    // The header is the words straight after `{\rtf1`.
    let mut header_end = 0;
    for (number, atom) in atoms.iter().enumerate() {
        match (&atom.kind, number) {
            (Kind::Open, 0) => header_end = atom.end,
            (Kind::Hidden, _) if atom.word.is_some() => header_end = atom.end,
            _ => break,
        }
    }
    doc.header_end = header_end;
    doc.atoms = atoms;
    doc.build_items();
    doc
}

fn set_face(entry: &mut Option<(i32, FontInfo)>, face: Face) {
    if let Some((_, info)) = entry.as_mut() {
        info.face = face;
    }
}

/// A face guessed from the font's name, for fonts whose family the file doesn't say.
fn face_by_name(name: &str, said: Face) -> Face {
    let lower = name.to_lowercase();
    if ["courier", "consolas", "mono", "lucida console", "fixed", "terminal", "menlo", "typewriter"].iter().any(|n| lower.contains(n)) {
        Face::Fixed
    } else if ["times", "georgia", "garamond", "cambria", "serif", "book antiqua", "palatino", "century", "minion"].iter().any(|n| lower.contains(n)) && !lower.contains("sans") {
        Face::Serif
    } else {
        said
    }
}

/// A byte of `\'hh` as the character it is in the font's character set.
fn decode_byte(doc: &Doc, font: i32, byte: u8) -> String {
    if byte < 0x80 {
        return (byte as char).to_string();
    }
    let charset = doc.fonts.get(&font).map_or(0, |info| info.charset);
    if charset == 2 {
        // A symbol font: bullets are 0xB7 in Symbol.
        return match byte {
            0xB7 => "\u{2022}".to_string(),
            _ => "\u{b7}".to_string(),
        };
    }
    let codepage = charset_codepage(charset).filter(|_| charset != 0).unwrap_or(doc.codepage);
    let bytes = [byte];
    let (text, _) = encoding_for(codepage).decode_without_bom_handling(&bytes);
    text.into_owned()
}

/// Steps over fallback characters after a `\u` escape: they belong to its atom if they follow it directly.
fn extend_or_hide(atoms: &mut Vec<Atom>, token: &Token, stack: &[State]) {
    if let Some(last) = atoms.last_mut()
        && matches!(last.kind, Kind::Char(_))
        && last.end == token.start
        && last.word.as_ref().is_some_and(|(name, _)| name == "u")
    {
        last.end = token.end;
        return;
    }
    let st = stack.last().unwrap();
    atoms.push(Atom { start: token.start, end: token.end, kind: Kind::Hidden, fmt: st.fmt, para: st.para, word: None });
}

#[derive(Default)]
struct PictScratch {
    blip: Option<Blip>,
    width_goal: i32,
    height_goal: i32,
    scale_x: i32,
    scale_y: i32,
    hex: Option<(usize, usize)>,
    binary: Option<(usize, usize)>,
}

impl PictScratch {
    fn word(&mut self, name: &str, number: Option<i32>) {
        match name {
            "pngblip" => self.blip = Some(Blip::Png),
            "jpegblip" => self.blip = Some(Blip::Jpeg),
            "emfblip" | "wmetafile" | "dibitmap" | "wbitmap" | "macpict" | "pmmetafile" => self.blip = Some(self.blip.unwrap_or(Blip::Other)),
            "picwgoal" => self.width_goal = number.unwrap_or(0),
            "pichgoal" => self.height_goal = number.unwrap_or(0),
            "picscalex" => self.scale_x = number.unwrap_or(100),
            "picscaley" => self.scale_y = number.unwrap_or(100),
            _ => {}
        }
    }

    fn hex_text(&mut self, token: &Token) {
        self.hex = Some(match self.hex {
            Some((from, _)) => (from, token.end),
            None => (token.start, token.end),
        });
    }

    fn finish(&self, chars: &[char], _start: usize) -> PictInfo {
        let (data, binary) = match (self.binary, self.hex) {
            (Some(range), _) => (range, true),
            (None, Some(range)) => (range, false),
            (None, None) => ((0, 0), false),
        };
        // The key is the data's length and a few of its characters, which tell pictures apart without reading all.
        let length = data.1.saturating_sub(data.0);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        length.hash(&mut hasher);
        for place in [0, 1, 2, 3, length / 3, length / 2, length - length.min(4), length.saturating_sub(1)] {
            if let Some(c) = chars.get(data.0 + place) {
                c.hash(&mut hasher);
            }
        }
        PictInfo {
            blip: self.blip.unwrap_or(Blip::Other),
            width_goal: self.width_goal,
            height_goal: self.height_goal,
            scale_x: if self.scale_x > 0 { self.scale_x } else { 100 },
            scale_y: if self.scale_y > 0 { self.scale_y } else { 100 },
            data,
            binary,
            key: hasher.finish(),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Making paragraphs

const BLACK: Color32 = Color32::from_rgb(0, 0, 0);

impl Doc {
    pub fn colour(&self, index: i32) -> Option<Color32> {
        if index <= 0 {
            return None;
        }
        self.colours.get(index as usize).copied().flatten().map(|(r, g, b)| Color32::from_rgb(r, g, b))
    }

    /// How characters of this format are drawn.
    pub fn look_of(&self, fmt: &CharFmt) -> Look {
        let face = self.fonts.get(&fmt.font).map_or(Face::Sans, |font| font.face);
        Look {
            strong: fmt.bold,
            italic: fmt.italic,
            underline: fmt.underline,
            strike: fmt.strike,
            colour: Some(self.colour(fmt.fg).unwrap_or(BLACK)),
            highlight: self.colour(fmt.bg),
            face,
            half_points: fmt.size.clamp(2, 1000) as u16,
            script: fmt.script,
            ..Look::default()
        }
    }

    pub fn unit(&self, at: At) -> &Unit {
        match &self.items[at.item] {
            Item::Para(unit) => unit,
            Item::Row(row) => &row.cells[at.cell].units[at.unit],
        }
    }

    /// The paragraph a place in the file belongs to. A place in the `\par` that ends one is still that one's; a place
    /// in a picture is the text before it, if there is any.
    pub fn unit_at(&self, pos: usize) -> Option<At> {
        if self.order.is_empty() {
            return None;
        }
        let after = self.order.partition_point(|(start, _)| *start <= pos);
        let mut number = after.saturating_sub(1);
        // The text before a picture, when the place is where the picture starts.
        if number > 0 && self.unit(self.order[number].1).picture.is_some() && self.unit(self.order[number - 1].1).picture.is_none() && self.unit(self.order[number - 1].1).end == pos {
            number -= 1;
        }
        Some(self.order[number].1)
    }

    /// The index in `order` of a paragraph.
    pub fn order_of(&self, at: At) -> Option<usize> {
        self.order.iter().position(|(_, other)| *other == at)
    }

    fn build_items(&mut self) {
        let atoms = std::mem::take(&mut self.atoms);
        let mut items: Vec<Item> = Vec::new();
        let mut seg_start = 0;
        let mut first_atom = 0;
        let mut edges: Vec<i32> = Vec::new();
        let mut cell_units: Vec<Unit> = Vec::new();
        let mut cells: Vec<Cell> = Vec::new();
        let mut row_start = 0;
        let mut left_edge = 0;
        for (number, atom) in atoms.iter().enumerate() {
            match &atom.kind {
                Kind::Hidden => match atom.word.as_ref().map(|(name, value)| (name.as_str(), *value)) {
                    Some(("trowd", _)) => edges.clear(),
                    Some(("cellx", Some(value))) => edges.push(value),
                    _ => {}
                },
                Kind::Par | Kind::Cell => {
                    let ended = if atom.kind == Kind::Cell { End::Cell } else { End::Par };
                    let units = self.units_from(&atoms[first_atom..number], seg_start, Some(atom), ended);
                    seg_start = atom.end;
                    first_atom = number + 1;
                    for unit in units {
                        let in_cell = unit.picture.is_none() && (ended == End::Cell || unit.para.in_table) || (unit.picture.is_some() && (!cell_units.is_empty() || !cells.is_empty() || unit.para.in_table));
                        if in_cell {
                            if cell_units.is_empty() && cells.is_empty() {
                                row_start = unit.start;
                                left_edge = 0;
                            }
                            let last = unit.ended_by == End::Cell;
                            cell_units.push(unit);
                            if last {
                                let right = edges.get(cells.len()).copied().unwrap_or(left_edge + 2000);
                                cells.push(Cell { units: std::mem::take(&mut cell_units), left: left_edge, right });
                                left_edge = right;
                            }
                        } else {
                            flush_row(&mut items, &mut cells, &mut cell_units, &edges, row_start, 0);
                            items.push(Item::Para(unit));
                        }
                    }
                }
                Kind::Row => {
                    flush_row(&mut items, &mut cells, &mut cell_units, &edges, row_start, atom.end);
                }
                _ => {}
            }
        }
        flush_row(&mut items, &mut cells, &mut cell_units, &edges, row_start, 0);
        if first_atom < atoms.len() {
            for unit in self.units_from(&atoms[first_atom..], seg_start, None, End::File) {
                items.push(Item::Para(unit));
            }
        }
        self.items = items;
        self.atoms = atoms;
        let mut order = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            match item {
                Item::Para(unit) => order.push((unit.start, At { item: index, cell: 0, unit: 0 })),
                Item::Row(row) => {
                    for (cell_index, cell) in row.cells.iter().enumerate() {
                        for (unit_index, unit) in cell.units.iter().enumerate() {
                            order.push((unit.start, At { item: index, cell: cell_index, unit: unit_index }));
                        }
                    }
                }
            }
        }
        self.order = order;
    }

    /// The paragraph (or paragraphs and pictures, if there are pictures in it) of these atoms, which end at `term`.
    fn units_from(&self, atoms: &[Atom], seg_start: usize, term: Option<&Atom>, ended: End) -> Vec<Unit> {
        let end_of_all = term.map_or_else(|| atoms.last().map_or(seg_start, |a| a.end), |t| t.start);
        let term_end = term.map_or(end_of_all, |t| t.end);
        // Cut the atoms at each picture.
        let mut parts: Vec<(usize, usize, Option<&Atom>)> = Vec::new();
        let mut from = 0;
        for (number, atom) in atoms.iter().enumerate() {
            if matches!(atom.kind, Kind::Picture(_)) {
                parts.push((from, number, None));
                parts.push((number, number + 1, Some(atom)));
                from = number + 1;
            }
        }
        parts.push((from, atoms.len(), None));
        let mut units = Vec::new();
        let last_part = parts.len() - 1;
        for (index, (a, b, picture)) in parts.into_iter().enumerate() {
            if let Some(atom) = picture {
                units.push(self.picture_unit(atom));
                continue;
            }
            let slice = &atoms[a..b];
            let is_last = index == last_part;
            let had_picture = index > 0;
            // An empty stretch before or between pictures isn't a paragraph; the one at the end always is, to hold the
            // end of the paragraph.
            if slice.is_empty() && !is_last {
                continue;
            }
            let start = if index == 0 { seg_start } else { slice.first().map_or(end_of_all, |a| a.start) };
            let start = if had_picture && slice.is_empty() { end_of_all } else { start };
            let start = if had_picture { atoms[a.saturating_sub(1)].end.min(start.max(atoms[a.saturating_sub(1)].end)) } else { start };
            let end = if is_last { end_of_all } else { slice.last().map_or(start, |a| a.end) };
            let unit_term_end = if is_last { term_end } else { end };
            let mut unit = self.text_unit(slice, start, end, unit_term_end, term, if is_last { ended } else { End::Par }, had_picture);
            if !is_last {
                unit.ended_by = End::Par;
            }
            units.push(unit);
        }
        units
    }

    fn picture_unit(&self, atom: &Atom) -> Unit {
        let Kind::Picture(info) = &atom.kind else { unreachable!() };
        let (width, height) = picture_size(info);
        let mut run = Run::new(0, "", Look::default());
        run.end = atom.end - atom.start;
        run.replace = Some(" ".to_string());
        run.atomic = true;
        let mut block = RichBlock::new(rich_view_kind_image(info.key, width, height), 0, 0, vec![run]);
        block.para = Some(para_style(&atom.para, &atom.fmt, false));
        Unit { start: atom.start, end: atom.end, term_end: atom.end, block: block.seal(), fmts: vec![atom.fmt], para: atom.para, mark: atom.fmt, has_pard: false, ctrl_at: atom.start, marker: None, picture: Some(info.clone()), ended_by: End::Par }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_unit(&self, atoms: &[Atom], start: usize, end: usize, term_end: usize, term: Option<&Atom>, ended: End, after_picture: bool) -> Unit {
        let first_visible = atoms.iter().position(Atom::visible);
        let para = first_visible.map(|n| atoms[n].para).or_else(|| term.map(|t| t.para)).or_else(|| atoms.last().map(|a| a.para)).unwrap_or_default();
        let mark = term.map_or_else(|| atoms.last().map_or(CharFmt::plain(self.default_font), |a| a.fmt), |t| t.fmt);
        // Where the paragraph's own words go.
        let before_text = &atoms[..first_visible.unwrap_or(atoms.len())];
        let pard = before_text.iter().rposition(|a| a.word.as_ref().is_some_and(|(name, _)| name == "pard"));
        let (has_pard, ctrl_at) = match pard {
            Some(n) => (true, before_text[n].end),
            None => {
                let place = atoms.iter().find(|a| !(matches!(a.kind, Kind::Close | Kind::Row) || (a.kind == Kind::Hidden && a.word.is_none()))).map_or(start, |a| a.start);
                (false, place)
            }
        };
        // The list mark and the group that goes with it.
        let mut marker = None;
        if let Some(n) = atoms.iter().position(|a| matches!(a.kind, Kind::Marker(_))) {
            let Kind::Marker(text) = &atoms[n].kind else { unreachable!() };
            let mut range_end = atoms[n].end;
            let mut m = n + 1;
            while m < atoms.len() && atoms[m].kind == Kind::Hidden && atoms[m].word.is_none() {
                m += 1;
            }
            if m + 1 < atoms.len() && atoms[m].kind == Kind::Open && atoms[m + 1].kind == Kind::Hidden && atoms[m + 1].word.is_none() && self.chars.get(atoms[m + 1].start..atoms[m + 1].end) == Some(&['\\', '*'][..]) {
                let mut depth = 0;
                for later in atoms.iter().skip(m) {
                    match later.kind {
                        Kind::Open => depth += 1,
                        Kind::Close => depth -= 1,
                        _ => {}
                    }
                    if depth == 0 {
                        range_end = later.end;
                        break;
                    }
                }
            }
            let shown = marker_text(text);
            marker = Some(MarkerInfo { range: (atoms[n].start, range_end), numbered: shown.chars().any(|c| c.is_alphanumeric()), text: shown });
        }
        // Runs.
        let mut runs: Vec<Run> = Vec::new();
        let mut fmts: Vec<CharFmt> = Vec::new();
        let plain = CharFmt::plain(self.default_font);
        for atom in atoms {
            let rel = (atom.start - start, atom.end - start);
            match &atom.kind {
                Kind::Text if !atom.fmt.hidden => {
                    let text: String = self.chars[atom.start..atom.end].iter().collect();
                    if let (Some(prev), Some(prev_fmt)) = (runs.last_mut(), fmts.last())
                        && prev.replace.is_none()
                        && prev.conceal.is_none()
                        && prev.end == rel.0
                        && *prev_fmt == atom.fmt
                        && prev.task.is_none()
                    {
                        prev.text.push_str(&text);
                        prev.end = rel.1;
                        continue;
                    }
                    runs.push(Run::new(rel.0, &text, self.look_of(&atom.fmt)));
                    fmts.push(atom.fmt);
                }
                Kind::Char(shown) if !atom.fmt.hidden => {
                    let source: String = self.chars[atom.start..atom.end].iter().collect();
                    let mut run = Run::new(rel.0, &source, self.look_of(&atom.fmt));
                    run.replace = Some(if shown == "\t" { "      ".to_string() } else { shown.clone() });
                    run.atomic = true;
                    runs.push(run);
                    fmts.push(atom.fmt);
                }
                _ => {
                    if let Some(prev) = runs.last_mut().filter(|r| r.conceal.is_some() && r.end == rel.0) {
                        prev.end = rel.1;
                        continue;
                    }
                    let mut run = Run::new(rel.0, "", Look::default());
                    run.end = rel.1;
                    run.conceal = Some(Conceal { zone: (usize::MAX, usize::MAX), instead: String::new() });
                    run.mark = true;
                    run.atomic = true;
                    runs.push(run);
                    fmts.push(plain);
                }
            }
        }
        // A paragraph's runs cover all of it, including the hidden words at its start that came before the first atom.
        let blank_end = !after_picture && first_visible.is_none() && atoms.is_empty() && ended == End::File;
        let kind = if (after_picture && first_visible.is_none()) || (ended == End::File && first_visible.is_none()) || blank_end {
            crate::rich_view::BlockKind::Blank
        } else {
            crate::rich_view::BlockKind::Text { heading: 0 }
        };
        let mut block = RichBlock::new(kind, 0, 0, runs);
        let mut style = para_style(&para, &mark, marker.is_some());
        if let Some(info) = &marker {
            block.marker = Some((info.text.clone(), None));
            if para.left == 0 && para.first == 0 {
                style.left = 24.0;
                style.first = -24.0;
            }
        } else if para.list > 0 && para.left == 0 && para.first == 0 {
            block.marker = Some(("\u{2022}".to_string(), None));
            style.left = 24.0;
            style.first = -24.0;
        }
        block.para = Some(style);
        Unit { start, end, term_end, block: block.seal(), fmts, para, mark, has_pard, ctrl_at, marker, picture: None, ended_by: ended }
    }
}

fn rich_view_kind_image(id: u64, width: u32, height: u32) -> crate::rich_view::BlockKind {
    crate::rich_view::BlockKind::Image { id, width, height }
}

/// What a list mark's text shows as.
fn marker_text(text: &str) -> String {
    let mapped: String = text
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n'))
        .map(|c| match c {
            '\u{f0b7}' | '\u{b7}' => '\u{2022}',
            '\u{f0a7}' | '\u{a7}' => '\u{25aa}',
            '\u{f0d8}' => '\u{27a2}',
            '\u{f0fc}' => '\u{2713}',
            c => c,
        })
        .collect();
    let trimmed = mapped.trim().to_string();
    if trimmed.is_empty() { "\u{2022}".to_string() } else { trimmed }
}

fn flush_row(items: &mut Vec<Item>, cells: &mut Vec<Cell>, cell_units: &mut Vec<Unit>, edges: &[i32], row_start: usize, row_end: usize) {
    if !cell_units.is_empty() {
        let left = cells.last().map_or(0, |c| c.right);
        let right = edges.get(cells.len()).copied().unwrap_or(left + 2000);
        cells.push(Cell { units: std::mem::take(cell_units), left, right });
    }
    if cells.is_empty() {
        return;
    }
    let cells = std::mem::take(cells);
    let start = cells.first().and_then(|c| c.units.first()).map_or(row_start, |u| u.start);
    let end = cells.last().and_then(|c| c.units.last()).map_or(row_start, |u| u.term_end);
    items.push(Item::Row(Row { start, end, row_end: if row_end > 0 { row_end } else { end }, edges: edges.to_vec(), cells }));
}

/// How a paragraph's format is laid out in pixels.
pub fn para_style(para: &ParaFmt, mark: &CharFmt, _list: bool) -> ParaStyle {
    ParaStyle {
        align: match para.align {
            1 => TextAlign::Centre,
            2 => TextAlign::Right,
            3 => TextAlign::Justified,
            _ => TextAlign::Left,
        },
        left: para.left.max(0) as f32 / TWIPS_PER_PIXEL,
        right: para.right.max(0) as f32 / TWIPS_PER_PIXEL,
        first: para.first as f32 / TWIPS_PER_PIXEL,
        before: para.before.max(0) as f32 / TWIPS_PER_PIXEL,
        after: para.after.max(0) as f32 / TWIPS_PER_PIXEL,
        line: if para.line > 0 { para.line as f32 / 240.0 } else { 0.0 },
        size: mark.size as f32 / 2.0 * crate::rich_view::PIXELS_PER_POINT,
        ink: BLACK,
    }
}

/// The size a picture is drawn at, in pixels, if the file says (otherwise 0: the picture's own).
pub fn picture_size(info: &PictInfo) -> (u32, u32) {
    let scale = |goal: i32, percent: i32| (goal as f32 * percent as f32 / 100.0 / TWIPS_PER_PIXEL).round().max(0.0) as u32;
    (scale(info.width_goal, info.scale_x), scale(info.height_goal, info.scale_y))
}

/// The bytes of a picture's data: read from the hex digits, or taken as they are if the file holds them raw.
pub fn picture_bytes(doc: &Doc, info: &PictInfo) -> Vec<u8> {
    let slice = doc.chars.get(info.data.0..info.data.1).unwrap_or(&[]);
    if info.binary {
        return slice.iter().filter_map(|c| u8::try_from(*c as u32).ok()).collect();
    }
    let mut bytes = Vec::with_capacity(slice.len() / 2);
    let mut high: Option<u8> = None;
    for c in slice {
        if let Some(digit) = c.to_digit(16) {
            match high.take() {
                Some(h) => bytes.push(h << 4 | digit as u8),
                None => high = Some(digit as u8),
            }
        }
    }
    bytes
}

#[cfg(test)]
pub(crate) mod samples {
    /// A document as WordPad writes it: CRLF line ends, a font and a colour table, a bullet and an escape.
    pub const WORDPAD: &str = "{\\rtf1\\ansi\\ansicpg1252\\deff0\\nouicompat\\deflang1033{\\fonttbl{\\f0\\fnil\\fcharset0 Calibri;}{\\f1\\fnil\\fcharset2 Symbol;}}\r\n{\\colortbl ;\\red255\\green0\\blue0;}\r\n{\\*\\generator Riched20 10.0.19041}\\viewkind4\\uc1 \r\n\\pard\\sa200\\sl276\\slmult1\\f0\\fs22\\lang9 Hello \\b world\\b0\\par\r\n\\cf1\\i Red italic\\i0\\cf0 caf\\'e9 and \\u8364? sign\\par\r\n{\\pntext\\f1\\'B7\\tab}{\\*\\pn\\pnlvlblt\\pnf1\\pnindent0{\\pntxtb\\'B7}}\\fi-360\\li720 Item one\\par\r\n{\\pntext\\f1\\'B7\\tab}\\fi-360\\li720 Item two\\par\r\n\\pard\\qc Centred {\\ul under}\\par\r\n}\r\n";
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn read(text: &str) -> Doc {
        parse(text.chars().collect())
    }

    /// What a unit shows, as the words on the page.
    pub(crate) fn shown(unit: &Unit) -> String {
        unit.block.runs.iter().map(|run| match (&run.replace, &run.conceal) {
            (Some(text), _) => text.clone(),
            (None, Some(_)) => String::new(),
            (None, None) => run.text.clone(),
        }).collect()
    }

    fn all_units(doc: &Doc) -> Vec<&Unit> {
        doc.order.iter().map(|(_, at)| doc.unit(*at)).collect()
    }

    #[test]
    fn tokens_cover_every_character_once() {
        let chars: Vec<char> = samples::WORDPAD.chars().collect();
        let tokens = tokenize(&chars);
        let mut at = 0;
        for token in &tokens {
            assert_eq!(token.start, at);
            assert!(token.end > token.start);
            at = token.end;
        }
        assert_eq!(at, chars.len());
    }

    #[test]
    fn atoms_and_units_cover_the_file_in_order() {
        let doc = read(samples::WORDPAD);
        let mut at = 0;
        for atom in &doc.atoms {
            assert_eq!(atom.start, at, "{atom:?}");
            at = atom.end;
        }
        assert_eq!(at, doc.chars.len());
        let units = all_units(&doc);
        let words: Vec<String> = units.iter().map(|u| shown(u)).collect();
        assert_eq!(words[0], "Hello world");
        assert_eq!(words[1], "Red italiccaf\u{e9} and \u{20ac} sign");
        for pair in units.windows(2) {
            assert_eq!(pair[0].term_end, pair[1].start, "paragraphs follow on");
        }
    }

    #[test]
    fn character_formats_fonts_and_colours_are_read() {
        let doc = read(samples::WORDPAD);
        let first = doc.unit(doc.order[0].1);
        let bold: Vec<_> = first.block.runs.iter().filter(|r| r.look.strong).map(|r| r.text.clone()).collect();
        assert_eq!(bold, vec!["world".to_string()]);
        let second = doc.unit(doc.order[1].1);
        let red = second.block.runs.iter().find(|r| r.text.contains("Red")).unwrap();
        assert!(red.look.italic);
        assert_eq!(red.look.colour, Some(Color32::from_rgb(255, 0, 0)));
        assert_eq!(red.look.half_points, 22);
        assert_eq!(doc.fonts.get(&0).map(|f| f.name.as_str()), Some("Calibri"));
        assert_eq!(doc.fonts.get(&1).map(|f| f.charset), Some(2));
        assert_eq!(doc.colours.len(), 2);
    }

    #[test]
    fn lists_alignment_and_underline_are_read() {
        let doc = read(samples::WORDPAD);
        let item = doc.unit(doc.order[2].1);
        assert_eq!(item.block.marker.as_ref().map(|m| m.0.as_str()), Some("\u{2022}"));
        assert_eq!(shown(item), "Item one");
        let para = item.block.para.unwrap();
        assert_eq!((para.left, para.first), (48.0, -24.0));
        let two = doc.unit(doc.order[3].1);
        assert!(two.marker.is_some());
        let centred = doc.unit(doc.order[4].1);
        assert_eq!(centred.block.para.unwrap().align, TextAlign::Centre);
        assert!(centred.block.runs.iter().any(|r| r.look.underline && r.text == "under"));
    }

    #[test]
    fn the_header_and_unknown_destinations_are_never_drawn() {
        let doc = read("{\\rtf1\\ansi{\\*\\unknown secret words}{\\info{\\title Not shown}}Shown\\par}");
        let units = all_units(&doc);
        assert_eq!(shown(units[0]), "Shown");
        assert!(units[0].block.runs.iter().any(|r| r.conceal.is_some()));
    }

    #[test]
    fn unicode_escapes_skip_their_fallbacks() {
        let doc = read("{\\rtf1\\ansi\\uc1 a\\u233?b\\u-10179?\\u-8704?c\\uc0 \\u8364 d\\par}");
        assert_eq!(shown(all_units(&doc)[0]), "a\u{e9}b\u{1F600}c\u{20ac}d");
    }

    #[test]
    fn tables_are_rows_of_cells() {
        let doc = read("{\\rtf1\\ansi\\trowd\\cellx3000\\cellx6000\\pard\\intbl One\\cell Two\\cell\\row\\pard After\\par}");
        let Item::Row(row) = &doc.items[0] else { panic!("{:?}", doc.items.len()) };
        assert_eq!(row.cells.len(), 2);
        assert_eq!(shown(&row.cells[0].units[0]), "One");
        assert_eq!(shown(&row.cells[1].units[0]), "Two");
        assert_eq!((row.cells[0].right, row.cells[1].right), (3000, 6000));
        let Item::Para(after) = &doc.items[1] else { panic!() };
        assert_eq!(shown(after), "After");
    }

    #[test]
    fn pictures_become_blocks_with_their_data() {
        let doc = read("{\\rtf1\\ansi Before {\\pict\\pngblip\\picw10\\pich10\\picwgoal1500\\pichgoal750 89504e47 0d0a}after\\par}");
        let units = all_units(&doc);
        assert_eq!(units.len(), 4, "the text before, the picture, the text after, and what's after the last paragraph");
        assert_eq!(shown(units[0]), "Before ");
        let info = units[1].picture.as_ref().unwrap();
        assert_eq!(info.blip, Blip::Png);
        assert_eq!(picture_bytes(&doc, info), vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a]);
        assert!(matches!(units[1].block.kind, crate::rich_view::BlockKind::Image { width: 100, height: 50, .. }));
        assert_eq!(shown(units[2]), "after");
    }
}

/// What File, New as, Rich Text document starts with: a page with one empty paragraph, in Arial.
pub const NEW_DOCUMENT: &str = "{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fswiss\\fcharset0 Arial;}}\r\n\\viewkind4\\uc1\\pard\\sa200\\sl276\\slmult1\\f0\\fs22\\par\r\n}\r\n";

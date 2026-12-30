//! An assembler for the DSP3210 in the syntax AT&T gave it, which looks like C: `*r3++ = a0 = a1 + *r1++ * *r2++`.
//! What the manual writes this takes, with these besides: `.word`, `.half`, `.byte`, `.float` (the chip's own), `.space`,
//! `.align`, `.org`, `.include "file"`, `.incbin "file"`, `name = value`, `lo(x)` and `hi(x)`; `//` and `/* */` for
//! comments, and `;` between instructions. `goto` and `call` go to an address and `pcgoto` and `pccall` to one that's
//! near, wherever the program's put.
//!
//! It refuses what the manual says AT&T's own did, and warns of answers that come too late to be used (see `rules`).
//! `.late` says that what follows means to have the older ones, and `.late off` that it doesn't any more.

use crate::float;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Program {
    pub origin: u32,
    /// Big endian.
    pub bytes: Vec<u8>,
    pub symbols: HashMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Whole(i64),
    Real(f64),
    /// In quotes.
    Text(String),
    Sign(&'static str),
}
use Token::*;

const SIGNS: [&str; 31] = [
    "<<<", ">>>", "$>>", "<<|", "<<", ">>", "++", "--", ">=", "&~", "+", "-", "*", "/", "&", "|", "^", "#", "(", ")", "=", ",", "~", ":", "%",
    "[", "]", "{", "}", "!", "@",
];

/// Something that's wrong, or worth saying: which file, its line from 0, and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub file: usize,
    pub line: usize,
    pub message: String,
}

/// What one statement became.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub file: usize,
    pub line: usize,
    pub address: u32,
    pub bytes: Vec<u8>,
    /// Or else it's data.
    pub instruction: bool,
    /// Whether late answers are meant here.
    pub late: bool,
}

/// A name's own place, or where it's used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub file: usize,
    pub line: usize,
}

/// A program and everything there's to say about it.
#[derive(Debug, Default)]
pub struct Listing {
    /// The first is the program's own.
    pub files: Vec<PathBuf>,
    pub origin: u32,
    pub bytes: Vec<u8>,
    pub made: Vec<Made>,
    pub symbols: HashMap<String, i64>,
    pub definitions: Vec<Place>,
    pub uses: Vec<Place>,
    pub problems: Vec<Fault>,
    pub warnings: Vec<Fault>,
}

/// Assembles a program to run at `origin`. An error has its line's number.
pub fn assemble(source: &str, origin: u32) -> Result<Program, String> {
    let listing = assemble_files(Path::new(""), source, origin, &|_| Err("there are no other files here".into()));
    match listing.problems.first() {
        Some(fault) => Err(format!("line {}: {}", fault.line + 1, fault.message)),
        None => Ok(Program { origin: listing.origin, bytes: listing.bytes, symbols: listing.symbols }),
    }
}

/// One instruction by itself, or nothing if it isn't one.
pub(crate) fn word(text: &str, address: u32) -> Option<u32> {
    let program = assemble(text, address).ok()?;
    Some(u32::from_be_bytes(program.bytes.try_into().ok()?))
}

/// Assembles a program, with the files it includes, which `read` fetches. It runs at `origin` unless it says otherwise by
/// `.org`. Every line that's wrong is among the problems.
pub fn assemble_files(path: &Path, source: &str, origin: u32, read: &dyn Fn(&Path) -> Result<Vec<u8>, String>) -> Listing {
    let mut listing = Listing { files: vec![path.to_path_buf()], origin, ..Listing::default() };
    let mut statements = Vec::new();
    gather(0, source, read, 0, &mut listing, &mut statements);
    // The first time round finds the labels, and the second what's given their values before they're reached.
    let mut binaries = HashMap::new();
    for pass in 0..3 {
        let last = pass == 2;
        listing.bytes.clear();
        listing.made.clear();
        listing.origin = origin;
        let mut late = false;
        for (file, number, tokens) in &statements {
            let from = listing.bytes.len();
            let mut line = Line {
                tokens,
                at: 0,
                symbols: &mut listing.symbols,
                here: listing.origin.wrapping_add(from as u32),
                first: pass == 0,
                last,
                late: &mut late,
                origin: &mut listing.origin,
                beside: &listing.files[*file],
                read,
                binaries: &mut binaries,
                defined: Vec::new(),
                used: Vec::new(),
                instruction: false,
            };
            let answer = line.statement(&mut listing.bytes);
            let (defined, used, instruction) = (line.defined, line.used, line.instruction);
            let place = |name: String| Place { name, file: *file, line: *number };
            if last {
                listing.definitions.extend(defined.into_iter().map(place));
                listing.uses.extend(used.into_iter().map(place));
            }
            if let Err(message) = answer {
                // Said once, and by the pass that knows the most; but a name that's there twice only the first sees.
                if last || pass == 0 && message.ends_with(TWICE) {
                    listing.problems.push(Fault { file: *file, line: *number, message });
                }
                // What it would have been, so that the rest is where it should be.
                if instruction {
                    listing.bytes.resize(from + 4, 0);
                }
                continue;
            }
            if last && listing.bytes.len() > from {
                let address = listing.origin.wrapping_add(from as u32);
                listing.made.push(Made { file: *file, line: *number, address, bytes: listing.bytes[from..].to_vec(), instruction, late });
            }
        }
    }
    crate::rules::check(&mut listing);
    listing.problems.sort_by_key(|fault| (fault.file, fault.line));
    listing
}

const TWICE: &str = " is there twice";

/// A file's statements, with those of the files it includes where it does.
fn gather(file: usize, source: &str, read: &dyn Fn(&Path) -> Result<Vec<u8>, String>, depth: usize, listing: &mut Listing, out: &mut Vec<(usize, usize, Vec<Token>)>) {
    for (line, tokens) in split(source) {
        let wrong = |listing: &mut Listing, message: String| listing.problems.push(Fault { file, line, message });
        let tokens = match tokens {
            Ok(tokens) => tokens,
            Err(message) => {
                wrong(listing, message);
                continue;
            }
        };
        if tokens.first() != Some(&Name(".include".into())) {
            out.push((file, line, tokens));
            continue;
        }
        let [_, Text(name)] = &tokens[..] else {
            wrong(listing, "a file's name in quotes is missing".into());
            continue;
        };
        if depth > 16 {
            wrong(listing, "files include each other too deeply".into());
            continue;
        }
        let path = beside(&listing.files[file], name);
        match read(&path) {
            Ok(bytes) => {
                listing.files.push(path);
                gather(listing.files.len() - 1, &String::from_utf8_lossy(&bytes), read, depth + 1, listing, out);
            }
            Err(problem) => wrong(listing, format!("{name} couldn't be read: {problem}")),
        }
    }
}

fn beside(file: &Path, name: &str) -> PathBuf {
    file.parent().unwrap_or(Path::new("")).join(name.replace('\\', "/"))
}

/// The statements of a source, each with its line from 0; or what's wrong with one.
fn split(source: &str) -> Vec<(usize, Result<Vec<Token>, String>)> {
    let mut statements = Vec::new();
    let mut comment = false;
    for (number, line) in source.lines().enumerate() {
        let mut rest = line;
        let mut tokens = Vec::new();
        let mut wrong = None;
        loop {
            if comment {
                let Some(end) = rest.find("*/") else { break };
                rest = &rest[end + 2..];
                comment = false;
            }
            rest = rest.trim_start();
            let Some(first) = rest.chars().next() else { break };
            if rest.starts_with("//") {
                break;
            } else if rest.starts_with("/*") {
                rest = &rest[2..];
                comment = true;
            } else if first == ';' {
                rest = &rest[1..];
                statements.push((number, Ok(std::mem::take(&mut tokens))));
            } else if first == '"' {
                let Some(end) = rest[1..].find('"') else {
                    wrong = Some("a \" is missing at the end".to_string());
                    break;
                };
                tokens.push(Text(rest[1..=end].to_string()));
                rest = &rest[end + 2..];
            } else if first.is_ascii_digit() {
                let hex = rest.starts_with("0x") || rest.starts_with("0X");
                let mut end = if hex { 2 } else { 0 };
                let b = rest.as_bytes();
                while end < b.len()
                    && (b[end].is_ascii_alphanumeric()
                        || !hex && (b[end] == b'.' || matches!(b[end], b'+' | b'-') && matches!(b[end - 1], b'e' | b'E')))
                {
                    end += 1;
                }
                let text = &rest[..end];
                let number = if hex { i64::from_str_radix(&text[2..], 16).ok().map(Whole) } else { text.parse().ok().map(Whole).or_else(|| text.parse().ok().map(Real)) };
                let Some(number) = number else {
                    wrong = Some(format!("{text} isn't a number"));
                    break;
                };
                tokens.push(number);
                rest = &rest[end..];
            } else if first.is_ascii_alphabetic() || first == '_' || first == '.' {
                let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(rest.len());
                tokens.push(Name(rest[..end].to_string()));
                rest = &rest[end..];
            } else if let Some(sign) = SIGNS.iter().find(|s| rest.starts_with(**s)) {
                tokens.push(Sign(sign));
                rest = &rest[sign.len()..];
            } else {
                wrong = Some(format!("what's {first} for?"));
                break;
            }
        }
        statements.push((number, wrong.map_or(Ok(tokens), Err)));
    }
    statements.retain(|(_, tokens)| tokens.as_ref().map_or(true, |tokens| !tokens.is_empty()));
    statements
}

struct Line<'a> {
    tokens: &'a [Token],
    at: usize,
    symbols: &'a mut HashMap<String, i64>,
    here: u32,
    first: bool,
    last: bool,
    late: &'a mut bool,
    origin: &'a mut u32,
    beside: &'a Path,
    read: &'a dyn Fn(&Path) -> Result<Vec<u8>, String>,
    binaries: &'a mut HashMap<PathBuf, Vec<u8>>,
    /// The names it gives, and those it uses.
    defined: Vec<String>,
    used: Vec<String>,
    instruction: bool,
}

type Answer<T> = Result<T, String>;

pub(crate) const FUNCTIONS: [&str; 15] =
    ["ic", "oc", "float16", "int16", "round", "ifalt", "ifaeq", "ifagt", "float32", "int32", "", "", "ieee", "dsp", "seed"];

pub(crate) const CONDITIONS: [(&str, u32); 40] = [
    ("false", 0), ("true", 1), ("pl", 2), ("mi", 3), ("ne", 4), ("eq", 5), ("vc", 6), ("vs", 7), ("cc", 8), ("cs", 9), ("ge", 10), ("lt", 11),
    ("gt", 12), ("le", 13), ("hi", 14), ("ls", 15), ("auc", 16), ("aus", 17), ("age", 18), ("alt", 19), ("ane", 20), ("aeq", 21), ("avc", 22),
    ("avs", 23), ("agt", 24), ("ale", 25), ("ibe", 32), ("ibf", 33), ("obf", 34), ("obe", 35), ("syc", 40), ("sys", 41), ("fbc", 42), ("fbs", 43),
    ("ir0c", 44), ("ir0s", 45), ("ir1c", 46), ("ir1s", 47), ("always", 1), ("never", 0),
];

/// The code of a CAU register's name.
pub(crate) fn register(name: &str) -> Option<u32> {
    match name {
        "pc" => return Some(15),
        "pcsh" => return Some(30),
        "sp" => return Some(25),
        "evtp" => return Some(26),
        _ => {}
    }
    match name.strip_prefix('r')?.parse().ok()? {
        n @ 0..15 => Some(n),
        n @ 15..20 => Some(n + 2),
        n @ 20..23 => Some(n + 4),
        _ => None,
    }
}
fn control(name: &str) -> Option<u32> {
    [("ps", 0), ("emr", 8), ("spc", 10), ("pcw", 12), ("dauc", 14), ("ctr", 15), ("ior0", 0), ("ior8", 8), ("ior12", 12), ("ior14", 14), ("ior15", 15)]
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, code)| *code)
}
fn accumulator(name: &str) -> Option<u32> {
    ["a0", "a1", "a2", "a3"].iter().position(|n| *n == name).map(|n| n as u32)
}

/// One side of a DAU instruction's sum.
enum Term {
    Field(u32),
    /// (Z = Y)
    Tap(u32, u32),
}

impl Line<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }
    fn name(&self, ahead: usize) -> Option<&str> {
        match self.tokens.get(self.at + ahead) {
            Some(Name(n)) => Some(n),
            _ => None,
        }
    }
    fn sign(&self, ahead: usize) -> &'static str {
        match self.tokens.get(self.at + ahead) {
            Some(Sign(s)) => s,
            _ => "",
        }
    }
    fn take(&mut self, sign: &str) -> bool {
        let there = self.sign(0) == sign;
        self.at += there as usize;
        there
    }
    fn must(&mut self, sign: &str) -> Answer<()> {
        if self.take(sign) { Ok(()) } else { Err(format!("a {sign} is missing{}", self.before())) }
    }
    fn before(&self) -> String {
        match self.peek() {
            None => " at the end".into(),
            Some(Name(n)) => format!(" before {n}"),
            Some(Sign(s)) => format!(" before {s}"),
            Some(Whole(n)) => format!(" before {n}"),
            Some(Real(n)) => format!(" before {n}"),
            Some(Text(text)) => format!(" before \"{text}\""),
        }
    }
    fn word(&mut self, word: &str) -> bool {
        let there = self.name(0) == Some(word);
        self.at += there as usize;
        there
    }
    fn a_register(&mut self) -> Option<u32> {
        let code = register(self.name(0)?)?;
        self.at += 1;
        Some(code)
    }
    fn need_register(&mut self) -> Answer<u32> {
        self.a_register().ok_or_else(|| format!("a register is missing{}", self.before()))
    }

    fn statement(&mut self, out: &mut Vec<u8>) -> Answer<()> {
        while let Some(name) = self.name(0).map(str::to_string)
            && self.sign(1) == ":"
        {
            self.at += 2;
            self.defined.push(name.clone());
            if self.symbols.insert(name.clone(), self.here as i64).is_some() && self.first {
                return Err(name + TWICE);
            }
        }
        let Some(first) = self.peek() else { return Ok(()) };
        if let Name(name) = first {
            let name = name.clone();
            if name.starts_with('.') {
                self.at += 1;
                return self.directive(&name, out);
            }
            let odd = name.strip_prefix(['r', 'a']).is_some_and(|n| n.parse::<u8>().is_ok());
            if self.sign(1) == "=" && !odd && register(&name).is_none() && control(&name).is_none() && accumulator(&name).is_none() {
                self.at += 2;
                let value = self.sum()?;
                self.defined.push(name.clone());
                self.symbols.insert(name, value);
                return self.end();
            }
        }
        self.instruction = true;
        let word = self.instruction()?;
        self.end()?;
        if !out.len().is_multiple_of(4) {
            return Err("an instruction has to begin at a multiple of four".into());
        }
        out.extend(word.to_be_bytes());
        Ok(())
    }
    fn end(&self) -> Answer<()> {
        if self.peek().is_none() { Ok(()) } else { Err(format!("something's missing or wrong{}", self.before())) }
    }

    fn directive(&mut self, name: &str, out: &mut Vec<u8>) -> Answer<()> {
        match name {
            ".late" => {
                *self.late = !self.word("off");
                self.word("on");
                return self.end();
            }
            ".org" => {
                let to = self.sum()? as u32;
                if out.is_empty() {
                    *self.origin = to;
                } else {
                    let more = to.wrapping_sub(self.here) as usize;
                    if more > 1 << 24 {
                        return Err("it's past there already".into());
                    }
                    out.resize(out.len() + more, 0);
                }
                return self.end();
            }
            ".incbin" => {
                let Some(Text(file)) = self.peek().cloned() else { return Err("a file's name in quotes is missing".into()) };
                self.at += 1;
                let path = beside(self.beside, &file);
                if !self.binaries.contains_key(&path) {
                    let bytes = (self.read)(&path).map_err(|problem| format!("{file} couldn't be read: {problem}"))?;
                    self.binaries.insert(path.clone(), bytes);
                }
                out.extend(&self.binaries[&path]);
                return self.end();
            }
            _ => {}
        }
        if name == ".align" || name == ".space" {
            let n = self.sum()? as usize;
            let n = if name == ".space" { n } else { out.len().next_multiple_of(n.max(1)) - out.len() };
            if n > 1 << 24 {
                return Err("that's too much".into());
            }
            out.resize(out.len() + n, 0);
            return self.end();
        }
        loop {
            match name {
                ".float" => {
                    let less = self.take("-");
                    let value = match self.peek() {
                        Some(Real(v)) => *v,
                        Some(Whole(v)) => *v as f64,
                        _ => return Err(format!("a number is missing{}", self.before())),
                    };
                    self.at += 1;
                    out.extend(float::from_f64(if less { -value } else { value }).to_be_bytes());
                }
                ".word" => out.extend((self.sum()? as u32).to_be_bytes()),
                ".half" => out.extend((self.sum()? as u16).to_be_bytes()),
                ".byte" => out.push(self.sum()? as u8),
                _ => return Err(format!("{name} isn't known")),
            }
            if !self.take(",") {
                return self.end();
            }
        }
    }

    // Numbers.
    fn sum(&mut self) -> Answer<i64> {
        let mut value = self.product()?;
        loop {
            value = match self.sign(0) {
                // As in 5 - r1.
                "-" if self.name(1).and_then(register).is_some() => return Ok(value),
                "+" => { self.at += 1; value.wrapping_add(self.product()?) }
                "-" => { self.at += 1; value.wrapping_sub(self.product()?) }
                "|" => { self.at += 1; value | self.product()? }
                "&" => { self.at += 1; value & self.product()? }
                _ => return Ok(value),
            };
        }
    }
    fn product(&mut self) -> Answer<i64> {
        let mut value = self.one()?;
        loop {
            value = match self.sign(0) {
                "*" => { self.at += 1; value.wrapping_mul(self.one()?) }
                "/" => { self.at += 1; value.checked_div(self.one()?).ok_or("a division by nothing")? }
                "<<" => { self.at += 1; value << (self.one()? & 63) }
                ">>" => { self.at += 1; value >> (self.one()? & 63) }
                _ => return Ok(value),
            };
        }
    }
    fn one(&mut self) -> Answer<i64> {
        if self.take("-") {
            return Ok(self.one()?.wrapping_neg());
        }
        if self.take("~") {
            return Ok(!self.one()?);
        }
        if self.take("(") {
            let value = self.sum()?;
            self.must(")")?;
            return Ok(value);
        }
        match self.peek() {
            Some(Whole(n)) => {
                let n = *n;
                self.at += 1;
                Ok(n)
            }
            Some(Name(name)) => {
                let name = name.clone();
                if register(&name).is_some() || accumulator(&name).is_some() || control(&name).is_some() {
                    return Err(format!("{name} can't be there"));
                }
                self.at += 1;
                if (name == "lo" || name == "hi") && self.take("(") {
                    let value = self.sum()?;
                    self.must(")")?;
                    return Ok(if name == "lo" { value & 0xFFFF } else { value >> 16 & 0xFFFF });
                }
                if name == "." {
                    return Ok(self.here as i64);
                }
                self.used.push(name.clone());
                match self.symbols.get(&name) {
                    Some(value) => Ok(*value),
                    None if self.last => Err(format!("{name} isn't defined anywhere")),
                    None => Ok(0),
                }
            }
            _ => Err(format!("a number is missing{}", self.before())),
        }
    }
    /// A number that fits sixteen bits, with a sign or without.
    fn short(&mut self) -> Answer<u32> {
        let value = self.sum()?;
        self.fits(value)
    }
    /// One that's made 32 bits by its sign.
    fn signed(&self, value: i64, long: u32) -> Answer<u32> {
        if self.last && long != 0 && (0x8000..0x1_0000).contains(&value) {
            return Err(format!("{value:#x} would be negative; (ushort24) or (short) may be what's meant"));
        }
        self.fits(value)
    }
    fn fits(&self, value: i64) -> Answer<u32> {
        // An address near the top of memory is as good as a negative one.
        let value = if (0xFFFF_8000..1 << 32).contains(&value) { value - (1 << 32) } else { value };
        if self.last && !(-0x8000..0x1_0000).contains(&value) {
            return Err(format!("{value} doesn't fit sixteen bits"));
        }
        Ok(value as u32 & 0xFFFF)
    }

    fn instruction(&mut self) -> Answer<u32> {
        let always = 1 << 5;
        if self.word("nop") {
            return Ok(0x20 << 26);
        }
        if self.word("ireturn") {
            return Ok(0x20 << 26 | 1 << 21 | 30 << 16);
        }
        if self.word("waiti") {
            return Ok(0x27 << 26 | 1 << 24 | 7 << 21 | 1 << 10 | 10);
        }
        if self.word("sftrst") {
            return Ok(0x27 << 26 | 1 << 24 | 1 << 10 | 10);
        }
        if self.word("return") {
            self.must("(")?;
            let r = self.need_register()?;
            self.must(")")?;
            return Ok(0x20 << 26 | 1 << 21 | r << 16);
        }
        for (word, bits) in [("do", 0), ("dolock", 1 << 24), ("doblock", 1 << 23)] {
            if self.word(word) {
                let k = if word == "doblock" { 0 } else {
                    let k = self.sum()?;
                    self.must(",")?;
                    k
                };
                if !(0..128).contains(&k) {
                    return Err("a loop has 1 to 128 instructions, so 0 to 127 here".into());
                }
                let head = 0x23 << 26 | bits | (k as u32) << 11;
                if let Some(r) = self.a_register() {
                    return Ok(head | 1 << 25 | r);
                }
                let l = self.sum()?;
                if !(0..2048).contains(&l) {
                    return Err("a loop is done 1 to 2048 times, so 0 to 2047 here".into());
                }
                return Ok(head | l as u32);
            }
        }
        if self.word("if") {
            self.must("(")?;
            if let Some(r) = self.a_register() {
                self.must("--")?;
                self.must(">=")?;
                if self.sum()? != 0 {
                    return Err("only 0 can be there".into());
                }
                self.must(")")?;
                let near = self.goes("goto")?.ok_or("a goto is missing")?;
                let (b, n) = self.place(near)?;
                return Ok(0x03 << 26 | r << 21 | b << 16 | n);
            }
            let name = self.name(0).unwrap_or_default().to_string();
            let Some((_, code)) = CONDITIONS.iter().find(|(n, _)| *n == name) else { return Err(format!("{name} isn't a condition")) };
            self.at += 1;
            self.must(")")?;
            if let Some(near) = self.goes("goto")? {
                let (b, n) = self.place(near)?;
                return Ok(0x20 << 26 | code << 21 | b << 16 | n);
            }
            return self.arithmetic(code << 5, true);
        }
        if let Some(near) = self.goes("goto")? {
            if near || register(self.name(0).unwrap_or_default()).is_some() {
                let (b, n) = self.place(near)?;
                return Ok(0x20 << 26 | 1 << 21 | b << 16 | n);
            }
            let to = self.far()?;
            return Ok(0x28 << 26 | (to >> 16) << 21 | to & 0xFFFF);
        }
        if let Some(near) = self.goes("call")? {
            let by = |line: &mut Self| {
                line.must("(")?;
                let m = line.need_register()?;
                line.must(")").map(|()| m)
            };
            if near || register(self.name(0).unwrap_or_default()).is_some() {
                let (b, n) = self.place(near)?;
                return Ok(0x04 << 26 | by(self)? << 21 | b << 16 | n);
            }
            let to = self.far()?;
            return Ok(0x38 << 26 | (to >> 16) << 21 | by(self)? << 16 | to & 0xFFFF);
        }
        // A DAU instruction gives an accumulator something, perhaps after giving it to memory.
        if self.name(0).and_then(accumulator).is_some() {
            return self.float_instruction(7);
        }
        if self.sign(0) == "*" {
            let start = self.at;
            if let Ok(z) = self.field(false)
                && self.take("=")
                && self.name(0).and_then(accumulator).is_some()
                && self.sign(1) == "="
            {
                return self.float_instruction(z);
            }
            self.at = start;
            return self.store();
        }
        if let Some(code) = self.name(0).and_then(control) {
            self.at += 1;
            self.must("=")?;
            let start = self.at;
            let w = self.size(false)?.unwrap_or(if code == 14 || code == 15 { 0 } else { 3 });
            if self.sign(0) == "*" {
                let (p, i) = self.pointer()?;
                return Ok(0x27 << 26 | 1 << 25 | w << 21 | code << 16 | p << 11 | i);
            }
            self.at = start;
            let w = self.size(true)?.unwrap_or(if code == 14 || code == 15 { 0 } else { 2 });
            let r = self.need_register()?;
            return Ok(0x27 << 26 | 1 << 24 | w << 21 | r << 16 | 1 << 10 | code);
        }
        self.arithmetic(always, false)
    }

    /// `goto` or `call`, and whether it's the near kind.
    fn goes(&mut self, what: &str) -> Answer<Option<bool>> {
        let near = format!("pc{what}");
        Ok(if self.word(what) { Some(false) } else if self.word(&near) { Some(true) } else { None })
    }
    /// Where a branch goes: a register and what's added to it.
    fn place(&mut self, near: bool) -> Answer<(u32, u32)> {
        if near {
            let to = self.sum()?;
            return Ok((15, self.fits(to - self.here as i64 - 8)?));
        }
        let Some(b) = self.a_register() else { return Ok((0, self.short()?)) };
        let n = match self.sign(0) {
            "+" => { self.at += 1; self.short()? }
            "-" => self.short()?,
            _ => 0,
        };
        Ok((b, n))
    }
    fn far(&mut self) -> Answer<u32> {
        let to = self.sum()?;
        if self.last && !(0..1 << 24).contains(&to) { Err(format!("{to:#x} doesn't fit 24 bits")) } else { Ok(to as u32 & 0xFF_FFFF) }
    }

    /// `(short)` and so on, as a move's W field.
    fn size(&mut self, store: bool) -> Answer<Option<u32>> {
        if self.sign(0) != "(" || self.sign(2) != ")" {
            return Ok(None);
        }
        let w = match self.name(1) {
            Some("byte") => 0,
            Some("char") => 1,
            Some("ushort") if !store => 2,
            Some("short") => if store { 2 } else { 3 },
            Some("hbyte") => 4,
            Some("long") => 7,
            _ => return Ok(None),
        };
        self.at += 3;
        Ok(Some(w))
    }
    /// *rP, *rP++, *rP-- or *rP++rI for the CAU.
    fn pointer(&mut self) -> Answer<(u32, u32)> {
        self.must("*")?;
        let p = self.need_register()?;
        let i = if self.take("++") { self.a_register().unwrap_or(23) } else if self.take("--") { 22 } else { 0 };
        Ok((p, i))
    }
    fn store(&mut self) -> Answer<u32> {
        let direct = self.name(1).and_then(register).is_none();
        let (place, long) = if direct {
            self.at += 1;
            (self.sum()? as u32 & 0xFFFF, false)
        } else {
            let (p, i) = self.pointer()?;
            (p << 11 | i, true)
        };
        self.must("=")?;
        let w = self.size(true)?;
        if let Some(code) = self.name(0).and_then(control)
            && long
        {
            self.at += 1;
            let w = w.unwrap_or(if code == 14 || code == 15 { 0 } else { 2 });
            return Ok(0x27 << 26 | 1 << 25 | 1 << 24 | w << 21 | code << 16 | place);
        }
        let r = self.need_register()?;
        Ok((if long { 0x27 } else { 0x07 }) << 26 | 1 << 24 | w.unwrap_or(7) << 21 | r << 16 | place)
    }

    /// Everything else the CAU does. `condition` is in its place.
    fn arithmetic(&mut self, condition: u32, conditional: bool) -> Answer<u32> {
        const NAMES: [(&str, u32); 11] =
            [("+", 0), ("<<", 1), ("#", 3), ("-", 4), ("&~", 6), ("^", 8), (">>>", 9), ("|", 10), ("<<<", 11), (">>", 12), ("$>>", 13)];
        let start = self.at;
        let mut long = 1;
        if self.sign(0) == "(" {
            long = self.width()?;
        }
        let first = self.need_register()?;
        let given = self.take("=");
        if !given {
            // Compares, or tests bits.
            let f = if self.take("-") { 7 } else if self.take("&") { 15 } else { return Err(format!("a = is missing{}", self.before())) };
            return if let Some(r) = self.a_register() {
                Ok(long << 31 | 0x06 << 26 | f << 21 | first << 11 | condition | r)
            } else if conditional {
                Err("a number can't be there with a condition".into())
            } else {
                Ok(long << 31 | 0x06 << 26 | 1 << 25 | f << 21 | first << 16 | self.short()?)
            };
        }
        if start != self.at - 2 {
            return Err("a size goes after the =".into());
        }
        let d = first;
        // From memory, or a register of the chip's.
        if !conditional {
            let here = self.at;
            let w = self.size(false)?;
            if self.sign(0) == "*" {
                let w = w.unwrap_or(7);
                if self.name(1).and_then(register).is_some() {
                    let (p, i) = self.pointer()?;
                    return Ok(0x27 << 26 | w << 21 | d << 16 | p << 11 | i);
                }
                self.at += 1;
                return Ok(0x07 << 26 | w << 21 | d << 16 | self.sum()? as u32 & 0xFFFF);
            }
            if let Some(code) = self.name(0).and_then(control) {
                self.at += 1;
                return Ok(0x27 << 26 | w.unwrap_or(if code == 14 || code == 15 { 0 } else { 2 }) << 21 | d << 16 | 1 << 10 | code);
            }
            self.at = here;
            if self.sign(0) == "(" && self.name(1) == Some("ushort24") {
                self.at += 3;
                let to = self.far()?;
                return Ok(0x30 << 26 | (to >> 16) << 21 | d << 16 | to & 0xFFFF);
            }
        }
        if self.sign(0) == "(" {
            long = self.width()?;
        }
        let head = long << 31 | 0x06 << 26 | d << 16;
        let by_registers = |f: u32, a: u32, b: u32| head | f << 21 | a << 11 | condition | b;
        if self.sign(0) == "-" && self.name(1).and_then(register).is_some() {
            // 0 - rS
            self.at += 1;
            let s = self.need_register()?;
            return Ok(by_registers(4, 0, s));
        }
        let Some(a) = self.a_register() else {
            if conditional {
                return Err("a number can't be there with a condition".into());
            }
            let n = self.sum()?;
            let n = self.signed(n, long)?;
            if self.take("-") {
                if self.need_register()? != d {
                    return Err("only the same register can be taken from a number".into());
                }
                return Ok(head | 1 << 25 | 2 << 21 | n);
            }
            return Ok(long << 31 | 0x05 << 26 | d << 21 | n);
        };
        if self.take("++") {
            return Ok(by_registers(0, a, 23));
        }
        if self.take("--") {
            return Ok(by_registers(0, a, 22));
        }
        if self.take("<<|") {
            return Ok(0x24 << 26 | d << 21 | a << 16 | self.short()?);
        }
        if self.peek().is_none() {
            // pc and pcsh are only for the kind with a number.
            return Ok(if a == 15 || a == 30 { long << 31 | 0x05 << 26 | d << 21 | a << 16 } else { by_registers(0, a, 0) });
        }
        if self.sign(0) == "*" || self.sign(0) == "/" {
            let twice = self.take("*") || !self.take("/");
            if self.sum()? != 2 {
                return Err("only 2 can be there".into());
            }
            return Ok(if twice { by_registers(0, a, a) } else { by_registers(13, a, 23) });
        }
        // `&` is tried last, since `&~` begins with it.
        let sign = self.sign(0);
        let f = if sign == "&" { 14 } else {
            NAMES.iter().find(|(n, _)| *n == sign).map(|(_, f)| *f).ok_or_else(|| format!("something's wrong{}", self.before()))?
        };
        self.at += 1;
        if let Some(b) = self.a_register() {
            return Ok(by_registers(f, a, b));
        }
        let n = self.sum()?;
        if (conditional || matches!(f, 9 | 11)) && n == 1 && matches!(f, 0 | 1 | 4 | 9 | 11 | 12 | 13) {
            // With one, there's a way for these: +n is 1.
            return Ok(if f == 4 { by_registers(0, a, 22) } else if matches!(f, 9 | 11) { by_registers(f, a, a) } else { by_registers(f, a, 23) });
        }
        if conditional || matches!(f, 9 | 11) {
            return Err("only 1 can be there, or a register".into());
        }
        match f {
            0 => Ok(long << 31 | 0x05 << 26 | d << 21 | a << 16 | self.signed(n, long)?),
            4 if a != d => Ok(long << 31 | 0x05 << 26 | d << 21 | a << 16 | self.fits(-n)?),
            _ if a != d => Err("with a number, both registers have to be the same".into()),
            _ => Ok(head | 1 << 25 | f << 21 | self.signed(n, long)?),
        }
    }
    fn width(&mut self) -> Answer<u32> {
        self.must("(")?;
        let long = self.word("long");
        if !long && !self.word("short") {
            return Err(format!("(long) or (short) is meant{}", self.before()));
        }
        self.must(")").map(|()| long as u32)
    }

    /// *rP, *rP++, *rP--, *rP++rI or, if it may be, an accumulator, for the DAU.
    fn field(&mut self, accumulators: bool) -> Answer<u32> {
        if accumulators && let Some(a) = self.name(0).and_then(accumulator) {
            self.at += 1;
            return Ok(a);
        }
        self.must("*")?;
        let p = self.need_register()?;
        if !(1..15).contains(&p) {
            return Err("only r1 to r14 can point for this".into());
        }
        let i = if self.take("++") {
            match self.a_register() {
                None => 7,
                Some(code @ 17..22) => code - 16,
                Some(_) => return Err("only r15 to r19 can be added for this".into()),
            }
        } else if self.take("--") { 6 } else { 0 };
        Ok(p << 3 | i)
    }
    fn term(&mut self) -> Answer<Term> {
        if self.take("(") {
            let z = self.field(false)?;
            self.must("=")?;
            let y = self.field(true)?;
            self.must(")")?;
            return Ok(Term::Tap(z, y));
        }
        self.field(true).map(Term::Field)
    }
    fn plus_or_minus(&mut self) -> Option<u32> {
        if self.take("+") { Some(0) } else if self.take("-") { Some(1) } else { None }
    }

    fn float_instruction(&mut self, z: u32) -> Answer<u32> {
        let n = self.name(0).and_then(accumulator).ok_or("an accumulator is missing")? << 21;
        self.at += 1;
        self.must("=")?;
        if let Some(name) = self.name(0)
            && self.sign(1) == "("
        {
            let g = FUNCTIONS.iter().position(|f| *f == name && !f.is_empty()).ok_or_else(|| format!("{name} isn't a function"))? as u32;
            self.at += 2;
            let y = self.field(true)?;
            self.must(")")?;
            if g == 13 && y & 0x78 == 0 {
                return Err("dsp() takes a number from memory".into());
            }
            return Ok(0x0F << 27 | g << 23 | n | y << 7 | z);
        }
        let less = self.take("-") as u32;
        let first = self.term()?;
        let build = |form: u32, m: u32, f: u32, s: u32, x: u32, y: u32, z: u32| {
            Ok(form << 29 | m << 26 | f << 24 | s << 23 | n | x << 14 | y << 7 | z)
        };
        let twice = || Err("it can go to memory only once".to_string());
        if self.take("*") {
            let x = self.field(true)?;
            return match first {
                Term::Field(y) => build(3, 4, 0, less, x, y, z),
                Term::Tap(z2, y) if z == 7 => build(2, 4, 0, less, x, y, z2),
                Term::Tap(..) => twice(),
            };
        }
        let Some(minus) = self.plus_or_minus() else {
            return match first {
                Term::Field(y) => build(1, 4, less, 0, 0, y, z),
                Term::Tap(..) => Err("for only that there's (*rZ = Y) * a0".into()),
            };
        };
        let second = self.term()?;
        if !self.take("*") {
            let Term::Field(x) = second else { return Err("the first of them is what can go to memory".into()) };
            return match first {
                Term::Field(y) => build(1, 5, less, minus, x, y, z),
                Term::Tap(z2, y) if z == 7 => build(1, 6, less, minus, x, y, z2),
                Term::Tap(..) => twice(),
            };
        }
        let third = self.field(true)?;
        let Term::Field(first) = first else { return Err("what's added can't go to memory here".into()) };
        match second {
            Term::Tap(z2, y) if first < 4 && z == 7 => build(2, first, less, minus, third, y, z2),
            Term::Tap(..) => Err("it has to be added to an accumulator, and go to memory only once".into()),
            Term::Field(y) if first < 4 => build(3, first, less, minus, third, y, z),
            Term::Field(m) if m < 4 => build(1, m, less, minus, third, first, z),
            Term::Field(x) if third < 4 => build(1, third, less, minus, x, first, z),
            _ => Err("only two of the three can come from memory".into()),
        }
    }
}

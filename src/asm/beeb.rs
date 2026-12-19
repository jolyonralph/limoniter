//! BeebAsm's way of writing 6502 source for the BBC Micro (and the Electron), read by Limoniter's own assembler.
//! Each statement is rewritten into the assembler's own forms, on a line of its own, with a map back to the line it
//! was written on, so errors and listings stay where the person wrote them.
//!
//! What it reads: `.label`, `name = value`, ORG, CPU, GUARD, CLEAR, SKIP, SKIPTO, ALIGN, FILL, EQUB, EQUW, EQUD,
//! EQUS, MAPCHAR, INCLUDE, INCBIN, PRINT, ERROR, ASSERT, COPYBLOCK, FOR and NEXT, IF, ELIF, ELSE and ENDIF, MACRO
//! and ENDMACRO, `{ }` scopes (a label in one belongs to it and what's inside it), and the files the source says to
//! put on a disc: SAVE, PUTFILE, PUTTEXT and PUTBASIC. Its expressions are the assembler's own with `&` for hex, EOR,
//! DIV and `^` for a power, LO() and HI(). The language is described in BeebAsm's own documentation; nothing here
//! is copied from its code.

use super::c64_syntax::{ident, rewrite_names, string_of};
use super::{Pass, split_operands};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A file the source asks to be put on the disc: SAVE's bytes from the memory it made, PUTFILE's, PUTTEXT's and
/// PUTBASIC's from files beside the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The name as the source gives it: Main, or D.Main for directory D.
    pub name: String,
    pub bytes: Vec<u8>,
    pub load: u32,
    pub exec: u32,
    /// A BASIC program (PUTBASIC), which a boot file loads with CHAIN rather than *RUN.
    pub basic: bool,
}

/// What a pass keeps of BeebAsm's own state: the addresses GUARD has marked.
#[derive(Default)]
pub struct State {
    pub guards: Vec<i64>,
}

/// Words only BeebAsm's source has.
const OWN_WORDS: [&str; 11] = ["equb", "equw", "equd", "equs", "skipto", "putfile", "putbasic", "puttext", "mapchar", "copyblock", "endmacro"];

/// Whether source is BeebAsm's: its file's ending, a comment near the top that names it, or words only it has.
pub fn looks_like(path: &Path, text: &str) -> bool {
    let ending = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(ending.as_str(), "beebasm" | "beeb") {
        return true;
    }
    looks_like_lines(text.lines())
}

/// Whether lines read as BeebAsm: one of its own words as a statement (two for FOR's NEXT, which others have too),
/// or a comment naming it at the top.
pub fn looks_like_lines<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    let mut marks = 0;
    for (n, line) in lines.take(4000).enumerate() {
        let code = strip_comment(line);
        if n < 20 && line.to_ascii_lowercase().contains("beebasm") && (line.trim_start().starts_with(['\\', ';'])) {
            return true;
        }
        for statement in split_statements(code) {
            let mut statement = statement.trim();
            // Labels in front: .name
            while let Some(rest) = statement.strip_prefix('.') {
                let name = ident(rest);
                if name.is_empty() {
                    break;
                }
                statement = rest[name.len()..].trim_start();
            }
            let word = statement.split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("").to_ascii_lowercase();
            let operands = statement[word.len().min(statement.len())..].trim();
            if OWN_WORDS.contains(&word.as_str()) {
                marks += 1;
            }
            // SAVE "name", start, end: the other assemblers' SAVE words have no quoted name first.
            if word == "save" && operands.starts_with('"') {
                marks += 1;
            }
            if word == "cpu" && matches!(operands, "0" | "1") {
                marks += 1;
            }
        }
        if marks >= 1 {
            return true;
        }
    }
    false
}

/// The line without its comment: from a \ or a ; outside quotes.
pub fn strip_comment(line: &str) -> &str {
    let mut quote = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quote = !quote,
            '\\' | ';' if !quote => return &line[..i],
            _ => {}
        }
    }
    line
}

/// The statements of a line: split at colons outside quotes, with each brace a statement of its own.
fn split_statements(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote = false;
    let char_quote = false;
    let chars: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // 'x' is a character; a quote after a letter or digit isn't the start of one.
        if !quote && !char_quote && c == '\'' && chars.get(i + 2) == Some(&'\'') {
            current.extend(&chars[i..i + 3]);
            i += 3;
            continue;
        }
        match c {
            '"' => {
                quote = !quote;
                current.push(c);
            }
            ':' if !quote => out.push(std::mem::take(&mut current)),
            '{' | '}' if !quote => {
                out.push(std::mem::take(&mut current));
                out.push(c.to_string());
            }
            _ => current.push(c),
        }
        i += 1;
    }
    out.push(current);
    out.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Block {
    /// A { } scope, by number.
    Scope(usize),
    /// A macro's body, which is a scope too, by number.
    Macro(usize),
    /// A FOR's body, with what it counts in: a scope as well, by number, so each round has names of its own.
    For(String, usize),
}

/// What the first pass over the source finds, for the second to use: each scope's labels (with whether they're
/// local to a loop or macro, so each round has its own), and the macros' names.
#[derive(Default, Clone)]
struct Known {
    labels: Vec<HashMap<String, bool>>,
    looped: Vec<bool>,
    macros: HashSet<String>,
}

struct Writer {
    known: Known,
    found: Known,
    stack: Vec<Block>,
    scopes: usize,
    out: String,
    map: Vec<usize>,
    /// MAPCHAR's table: the code each character is put as in EQUS.
    chars: [u8; 256],
}

/// Source in BeebAsm's way as the assembler's own, with for each line of the result the line it came from.
pub fn rewrite(text: &str) -> (String, Vec<usize>) {
    let first = run(text, Known::default());
    let second = run(text, first.found);
    (second.out, second.map)
}

fn run(text: &str, known: Known) -> Writer {
    let mut writer = Writer { known, found: Known { labels: vec![HashMap::new()], looped: vec![false], macros: HashSet::new() }, stack: Vec::new(), scopes: 1, out: String::new(), map: Vec::new(), chars: std::array::from_fn(|i| i as u8) };
    for (number, line) in text.lines().enumerate() {
        for statement in split_statements(strip_comment(line)) {
            writer.statement(number, statement.trim());
        }
    }
    writer.found.macros = writer.found.macros.clone();
    writer
}

/// The value of something written plainly: a number, a character, &hex, $hex or %binary.
fn plain_value(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Some(c) = text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        return (c.chars().count() == 1).then(|| c.chars().next().map_or(0, |c| c as i64));
    }
    if let Some(hex) = text.strip_prefix(['&', '$']) {
        return i64::from_str_radix(hex, 16).ok();
    }
    if let Some(bits) = text.strip_prefix('%') {
        return i64::from_str_radix(bits, 2).ok();
    }
    text.parse().ok()
}

impl Writer {
    fn push(&mut self, number: usize, line: String) {
        self.out.push_str(&line);
        self.out.push('\n');
        self.map.push(number);
    }

    fn in_loop(&self) -> bool {
        self.stack.iter().any(|b| matches!(b, Block::For(..) | Block::Macro(_)))
    }

    /// The scopes open, outermost first.
    fn chain(&self) -> Vec<usize> {
        self.stack
            .iter()
            .map(|b| match b {
                Block::Scope(n) | Block::Macro(n) | Block::For(_, n) => *n,
            })
            .collect()
    }

    fn mangled(name: &str, scope: usize, local: bool) -> String {
        format!("{}{name}__m{scope}", if local { "." } else { "" })
    }

    /// A label defined here, as the assembler is told it: its own name outside any scope, and a name of the scope's
    /// inside one.
    fn define(&mut self, name: &str) -> String {
        match self.chain().last() {
            None => {
                self.found.labels[0].insert(name.to_string(), false);
                name.to_string()
            }
            Some(&scope) => {
                let local = self.found.looped[scope];
                self.found.labels[scope].insert(name.to_string(), local);
                Self::mangled(name, scope, local)
            }
        }
    }

    /// A name used here: the label of the innermost scope that has one, or else as it is.
    fn resolve(&self, name: &str) -> Option<String> {
        if self.stack.iter().any(|b| matches!(b, Block::For(v, _) if v == name)) {
            return None;
        }
        self.chain().iter().rev().find_map(|scope| self.known.labels.get(*scope)?.get(name).map(|local| Self::mangled(name, *scope, *local)))
    }

    /// An expression as the assembler's own reads it.
    fn expr(&self, text: &str) -> String {
        let text = hex_prefixes(text);
        rewrite_names(&text, &|word| match word.to_ascii_lowercase().as_str() {
            "eor" => Some("xor".into()),
            "div" => Some("/".into()),
            "p" | "o" => None,
            _ => self.resolve(word),
        })
        .replace("P%", "*")
        .replace("O%", "*")
    }

    fn items(&self, operands: &str) -> Vec<String> {
        split_operands(operands).iter().map(|item| if string_of(item).is_some() { item.clone() } else { self.expr(item) }).collect()
    }

    fn statement(&mut self, number: usize, text: &str) {
        let mut text = text.trim();
        // Labels in front: .name, and what follows on the same statement.
        while let Some(rest) = text.strip_prefix('.') {
            let name = ident(rest);
            if name.is_empty() {
                break;
            }
            let label = self.define(name);
            self.push(number, format!("{label}:"));
            text = rest[name.len()..].trim_start();
        }
        if text.is_empty() {
            return;
        }
        if text == "{" {
            let looped = self.in_loop();
            self.stack.push(Block::Scope(self.scopes));
            self.found.labels.push(HashMap::new());
            self.found.looped.push(looped);
            self.scopes += 1;
            return;
        }
        if text == "}" {
            if matches!(self.stack.last(), Some(Block::Scope(_))) {
                self.stack.pop();
            } else {
                self.push(number, " error \"} has no { before it\"".into());
            }
            return;
        }
        let word = text.split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("");
        let upper = word.to_ascii_uppercase();
        let operands = text[word.len()..].trim();
        // name = value
        let name = ident(text);
        if !name.is_empty() && !is_directive(&upper) {
            let after = text[name.len()..].trim_start();
            if after.starts_with('=') && !after.starts_with("==") {
                let label = self.define(name);
                let value = self.expr(&after[1..]);
                return self.push(number, format!("{label} equ {value}"));
            }
        }
        let line = match upper.as_str() {
            "ORG" => format!(" org {}", self.expr(operands)),
            "CPU" => format!(" cpu {}", if operands.trim() == "1" { "65c02" } else { "6502" }),
            "GUARD" => format!(" beeb_guard {}", self.expr(operands)),
            "CLEAR" => format!(" beeb_clear {}", self.items(operands).join(", ")),
            "SKIP" => format!(" beeb_skip {}", self.expr(operands)),
            "SKIPTO" => format!(" beeb_skipto {}", self.expr(operands)),
            "ALIGN" => format!(" align {}", if operands.is_empty() { "256".to_string() } else { self.expr(operands) }),
            "FILL" => format!(" ds {}", self.items(operands).join(", ")),
            "EQUB" => format!(" byte {}", self.items(operands).join(", ")),
            "EQUW" => format!(" word {}", self.items(operands).join(", ")),
            "EQUD" => format!(" dd {}", self.items(operands).join(", ")),
            "EQUS" => {
                let items: Vec<String> = split_operands(operands)
                    .iter()
                    .map(|item| match string_of(item) {
                        Some(text) => text.chars().map(|c| format!("${:02x}", self.chars[(c as usize).min(255)])).collect::<Vec<_>>().join(","),
                        None => self.expr(item),
                    })
                    .filter(|s| !s.is_empty())
                    .collect();
                format!(" byte {}", items.join(", "))
            }
            "MAPCHAR" => {
                let values: Vec<Option<i64>> = split_operands(operands).iter().map(|i| plain_value(i)).collect();
                match values[..] {
                    [] => self.chars = std::array::from_fn(|i| i as u8),
                    [Some(from), Some(to)] => self.chars[(from & 255) as usize] = to as u8,
                    [Some(from), Some(last), Some(to)] if last >= from => {
                        for (n, c) in (from..=last).enumerate() {
                            self.chars[(c & 255) as usize] = (to + n as i64) as u8;
                        }
                    }
                    _ => return self.push(number, " error \"MAPCHAR takes a character and its code, or a first and last character and the first code\"".into()),
                }
                return;
            }
            "INCLUDE" => format!(" include {operands}"),
            "INCBIN" => format!(" incbin {operands}"),
            "PRINT" => {
                let mut parts: Vec<String> = Vec::new();
                for item in split_operands(operands) {
                    if string_of(&item).is_some() {
                        parts.push(item);
                    } else if let Some(hex) = item.strip_prefix('~') {
                        parts.push("/h".into());
                        parts.push(self.expr(hex));
                    } else {
                        parts.push("/d".into());
                        parts.push(self.expr(&item));
                    }
                }
                format!(" print {}", parts.join(", "))
            }
            "ERROR" => format!(" error {}", if operands.is_empty() { "\"ERROR\"".to_string() } else { self.items(operands).first().cloned().unwrap_or_default() }),
            "ASSERT" => format!(" beeb_assert {}", self.items(operands).join(", ")),
            "COPYBLOCK" => format!(" beeb_copyblock {}", self.items(operands).join(", ")),
            "SAVE" => format!(" beeb_save {}", self.items(operands).join(", ")),
            "PUTFILE" => format!(" beeb_put file, {}", self.items(operands).join(", ")),
            "PUTTEXT" => format!(" beeb_put text, {}", self.items(operands).join(", ")),
            "PUTBASIC" => format!(" beeb_put basic, {}", self.items(operands).join(", ")),
            "FOR" => {
                let items = split_operands(operands);
                let variable = items.first().cloned().unwrap_or_default();
                let rest: Vec<String> = items.iter().skip(1).map(|i| self.expr(i)).collect();
                self.stack.push(Block::For(variable.clone(), self.scopes));
                self.found.labels.push(HashMap::new());
                self.found.looped.push(true);
                self.scopes += 1;
                format!(" for {variable}, {}", rest.join(", "))
            }
            "NEXT" => {
                if matches!(self.stack.last(), Some(Block::For(..))) {
                    self.stack.pop();
                    " endr".to_string()
                } else {
                    " error \"NEXT has no FOR before it\"".to_string()
                }
            }
            "IF" => format!(" if {}", self.expr(operands)),
            "ELIF" => format!(" elseif {}", self.expr(operands)),
            "ELSE" => " else".to_string(),
            "ENDIF" => " endif".to_string(),
            "MACRO" => {
                let name = ident(operands);
                let params = operands[name.len()..].trim().trim_start_matches('(').trim_end_matches(')').to_string();
                self.found.macros.insert(name.to_ascii_lowercase());
                let looped = true;
                self.stack.push(Block::Macro(self.scopes));
                self.found.labels.push(HashMap::new());
                self.found.looped.push(looped);
                self.scopes += 1;
                format!(" macro {name} {params}")
            }
            "ENDMACRO" => {
                if matches!(self.stack.last(), Some(Block::Macro(_))) {
                    self.stack.pop();
                    " endm".to_string()
                } else {
                    " error \"ENDMACRO has no MACRO before it\"".to_string()
                }
            }
            _ => {
                // A macro's call, name args or name(args), or an instruction.
                let lower = word.to_ascii_lowercase();
                let called = self.known.macros.contains(&lower) || self.found.macros.contains(&lower);
                let operands = if called && operands.starts_with('(') && operands.ends_with(')') { &operands[1..operands.len() - 1] } else { operands };
                let args = if called { self.items(operands).join(", ") } else { self.expr(operands) };
                // In a macro, a macro's argument after # would be read as a hex number, so the value is bracketed.
                let args = match args.strip_prefix('#') {
                    Some(value) if self.stack.iter().any(|b| matches!(b, Block::Macro(_))) => format!("#({value})"),
                    _ => args,
                };
                format!(" {word} {args}")
            }
        };
        self.push(number, line);
    }
}

/// Words that are directives, so `name = value` isn't taken for them.
fn is_directive(upper: &str) -> bool {
    matches!(upper, "ORG" | "CPU" | "GUARD" | "CLEAR" | "SKIP" | "SKIPTO" | "ALIGN" | "FILL" | "EQUB" | "EQUW" | "EQUD" | "EQUS" | "MAPCHAR" | "INCLUDE" | "INCBIN" | "PRINT" | "ERROR" | "ASSERT" | "COPYBLOCK" | "SAVE" | "PUTFILE" | "PUTTEXT" | "PUTBASIC" | "FOR" | "NEXT" | "IF" | "ELIF" | "ELSE" | "ENDIF" | "MACRO" | "ENDMACRO")
}

/// &FF as $FF, where & starts a number (BeebAsm has no & operator).
fn hex_prefixes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                out.push(c);
            }
            None if c == '"' || (c == '\'' && chars.get(i + 2) == Some(&'\'')) => {
                quote = Some(c);
                out.push(c);
            }
            None if c == '&' && chars.get(i + 1).is_some_and(char::is_ascii_hexdigit) => out.push('$'),
            None => out.push(c),
        }
    }
    out
}

impl Pass<'_> {
    /// BeebAsm's own directives, as the rewriter writes them. False if it isn't one.
    pub(super) fn beeb_directive(&mut self, directive: &str, operands: &str) -> bool {
        let items = split_operands(operands);
        let value = |pass: &mut Self, at: usize| items.get(at).map(|i| pass.eval(i));
        match directive {
            "beeb_guard" => {
                if let Some(Ok(address)) = value(self, 0) {
                    self.beeb_state.guards.push(address);
                }
            }
            "beeb_clear" => {
                if let (Some(Ok(low)), Some(Ok(high))) = (value(self, 0), value(self, 1)) {
                    self.beeb_state.guards.retain(|g| *g < low || *g >= high);
                }
            }
            "beeb_skip" => match value(self, 0) {
                Some(Ok(count)) if (0..=0x10000).contains(&count) => self.emit(vec![0; count as usize]),
                Some(Ok(count)) => self.problem(crate::i18n::tf!("SKIP can't leave {count} bytes")),
                Some(Err(problem)) => self.problem(problem),
                None => self.problem(crate::i18n::tr("SKIP needs a number of bytes")),
            },
            "beeb_skipto" => match value(self, 0) {
                Some(Ok(address)) if address >= self.pc => {
                    let count = address - self.pc;
                    if count > 0x10000 {
                        self.problem(crate::i18n::tr("SKIPTO would leave more than the BBC Micro's memory"));
                    } else {
                        self.emit(vec![0; count as usize]);
                    }
                }
                Some(Ok(address)) => self.problem(crate::i18n::tf!("SKIPTO &{address:X} is behind where the code is, &{:X}", self.pc)),
                Some(Err(problem)) => self.problem(problem),
                None => self.problem(crate::i18n::tr("SKIPTO needs an address")),
            },
            "beeb_assert" => {
                if let Some(Ok(0)) = value(self, 0) {
                    let message = items.get(1).map(|m| super::unquote(m));
                    self.problem(match message {
                        Some(message) => crate::i18n::tf!("Assertion failed: {message}"),
                        None => crate::i18n::tf!("ASSERT {} failed", items[0]),
                    });
                } else if let Some(Err(problem)) = value(self, 0) {
                    self.problem(problem);
                }
            }
            "beeb_copyblock" => {
                let (Some(Ok(start)), Some(Ok(end)), Some(Ok(to))) = (value(self, 0), value(self, 1), value(self, 2)) else {
                    return true;
                };
                if self.last && end > start {
                    let bytes = self.out.image(start, end);
                    self.record(to, bytes);
                }
            }
            "beeb_save" => self.beeb_save(&items),
            "beeb_put" => self.beeb_put(&items),
            _ => return false,
        }
        true
    }

    /// SAVE "name", start, end [, exec [, load]]: the memory from start up to end, as it is now.
    fn beeb_save(&mut self, items: &[String]) {
        let name = items.first().map(|n| super::unquote(n)).unwrap_or_default();
        let values: Vec<Option<Result<i64, String>>> = (1..items.len()).map(|i| Some(self.eval(&items[i]))).collect();
        let mut numbers = Vec::new();
        for value in values.into_iter().flatten() {
            match value {
                Ok(v) => numbers.push(v),
                Err(problem) => return self.problem(problem),
            }
        }
        if name.is_empty() || numbers.len() < 2 {
            return self.problem(crate::i18n::tr("SAVE needs a name in quotes, a start address and an end address"));
        }
        let (start, end) = (numbers[0], numbers[1]);
        if end < start || start < 0 || end > 0x10000 {
            return self.problem(crate::i18n::tf!("SAVE's addresses &{start:X} to &{end:X} aren't a part of the 64K"));
        }
        if !self.last {
            return;
        }
        let exec = numbers.get(2).copied().unwrap_or(start);
        let load = numbers.get(3).copied().unwrap_or(start);
        let bytes = self.out.image(start, end);
        self.beeb_add(File { name, bytes, load: load as u32 & 0xFFFF, exec: exec as u32 & 0xFFFF, basic: false });
    }

    /// PUTFILE, PUTTEXT and PUTBASIC "file", "name" [, start [, exec]]: a file from beside the source.
    fn beeb_put(&mut self, items: &[String]) {
        let kind = items.first().map(String::as_str).unwrap_or("file");
        let local = items.get(1).map(|n| super::unquote(n)).unwrap_or_default();
        let name = items.get(2).map(|n| super::unquote(n)).unwrap_or_else(|| local.clone());
        let numbers: Vec<i64> = items.iter().skip(3).map(|i| self.eval(i).unwrap_or(0)).collect();
        if local.is_empty() {
            return self.problem(crate::i18n::tf!("{} needs the name of a file in quotes", kind.to_ascii_uppercase()));
        }
        let path = self.beside(&local);
        let bytes = match (self.read)(&path) {
            Ok(bytes) => bytes,
            Err(problem) => return self.problem(crate::i18n::tf!("{local} couldn't be read: {problem}")),
        };
        if !self.last {
            return;
        }
        let load = numbers.first().copied().unwrap_or(0x2000) as u32 & 0xFFFF;
        let exec = numbers.get(1).copied().map_or(load, |e| e as u32 & 0xFFFF);
        let file = match kind {
            "basic" => {
                let text = String::from_utf8_lossy(&bytes).replace('\r', "\n");
                let lines: Vec<&str> = text.lines().collect();
                match crate::basic_more::tokenise_bbc(&lines) {
                    Ok(program) => File { name, bytes: program, load: 0x1900, exec: 0x8023, basic: true },
                    Err(problem) => return self.problem(problem),
                }
            }
            "text" => {
                // Lines end in a carriage return on the BBC Micro.
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace('\n', "\r");
                File { name, bytes: text.into_bytes(), load, exec, basic: false }
            }
            _ => File { name, bytes, load, exec, basic: false },
        };
        self.beeb_add(file);
    }

    fn beeb_add(&mut self, file: File) {
        match self.out.beeb_files.iter_mut().find(|f| f.name.eq_ignore_ascii_case(&file.name)) {
            Some(old) => *old = file,
            None => self.out.beeb_files.push(file),
        }
    }

    /// An error where bytes are put on an address GUARD marked.
    pub(super) fn beeb_guarded(&mut self, address: i64, length: usize) {
        if let Some(guard) = self.beeb_state.guards.iter().copied().find(|g| *g >= address && *g < address + length as i64) {
            self.problem(crate::i18n::tf!("The code reaches &{guard:X}, which GUARD marked as not to be reached"));
        }
    }
}

/// The disc F9 makes from what the source says to save: each file, and a !BOOT that runs the first SAVE (or a
/// BASIC program's CHAIN), unless the source makes its own !BOOT.
pub fn disc(files: &[File], stem: &str) -> Result<Vec<u8>, String> {
    let all: Vec<crate::running::DiscFile> = files
        .iter()
        .map(|f| crate::running::DiscFile { name: f.name.clone(), bytes: f.bytes.clone(), load: 0xFF0000 | f.load, exec: 0xFF0000 | f.exec })
        .collect();
    let boot = match files.iter().find(|f| f.name.eq_ignore_ascii_case("!BOOT")) {
        Some(_) => None,
        None => {
            let first = files.iter().find(|f| !f.basic).or_else(|| files.first());
            first.map(|f| {
                let name = f.name.trim_start_matches("$.");
                if f.basic { format!("CHAIN \"{name}\"") } else { format!("*RUN {name}") }
            })
        }
    };
    crate::running::bbc_files_disc(stem, &all, boot.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::{Assembly, assemble, m6502::M6502};

    fn assemble_beeb(name: &str, text: &str) -> Assembly {
        assemble(&M6502, Path::new(name), text, &|path: &Path| Err(format!("{} isn't there", path.display())))
    }

    fn bytes_of(assembly: &Assembly) -> Vec<u8> {
        let (low, high) = (assembly.lowest().unwrap(), assembly.highest().unwrap());
        assembly.image(low, high)
    }

    #[test]
    fn the_starters_are_told_to_be_beebasm() {
        assert!(looks_like(Path::new("bars.asm"), crate::basic_starters::BBC_BEEBASM));
        assert!(!looks_like(Path::new("bars.asm"), crate::basic_starters::BBC_6502));
    }

    #[test]
    fn beebasm_source_is_told_from_others() {
        assert!(looks_like(Path::new("a.asm"), "ORG &2000\n.start LDA #1\nEQUB 1,2"));
        assert!(looks_like(Path::new("a.6502"), "\\ BeebAsm source\nlda #1"));
        assert!(looks_like(Path::new("game.beebasm"), "nop"));
        assert!(!looks_like(Path::new("a.asm"), "* = $c000\nstart lda #1\n.byte 1,2\nrts"));
        assert!(!looks_like(Path::new("a.asm"), "\torg $8000\nloop:\tjmp loop"));
    }

    #[test]
    fn labels_data_and_directives_make_the_bytes_beebasm_makes() {
        let source = "ORG &2000\n.start\n  LDA #&41 : JSR &FFEE\n  LDX #0\n.loop LDA text,X : BEQ done : JSR &FFEE : INX : BNE loop\n.done RTS\n.text EQUS \"Hi\", 13\nEQUW start, &1234\nEQUB 1, 2 : EQUD &01020304\nALIGN 16\nEQUB 9\n";
        let assembly = assemble_beeb("t.asm", source);
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let bytes = bytes_of(&assembly);
        assert_eq!(&bytes[..5], &[0xA9, 0x41, 0x20, 0xEE, 0xFF]);
        // The loop reads the text at its label, which follows the RTS.
        assert_eq!(assembly.symbols["start"], 0x2000);
        let text = assembly.symbols["text"] as usize - 0x2000;
        assert_eq!(&bytes[text..text + 3], &[b'H', b'i', 13]);
        assert_eq!(&bytes[text + 3..text + 7], &[0x00, 0x20, 0x34, 0x12]);
        assert_eq!(&bytes[text + 7..text + 13], &[1, 2, 4, 3, 2, 1]);
        // ALIGN 16 pads to the next multiple of 16 before the last EQUB.
        assert_eq!((assembly.highest().unwrap() - 1) % 16, 0);
        assert_eq!(*bytes.last().unwrap(), 9);
    }

    #[test]
    fn the_directives_each_do_what_beebasm_says() {
        let source = "ORG &1900\nSKIP 3\nEQUB 7\nSKIPTO &1910\nEQUB 8\nMAPCHAR 'A','Z',1\nEQUS \"AB\"\nMAPCHAR\nEQUS \"AB\"\nCPU 1\nBRA &1900\nCPU 0\nCOUNT = 3 + 4\nEQUB COUNT * 2, LO(&1234), HI(&1234), &10 AND 3, 5 EOR 1, 7 DIV 2, 2 ^ 3\nIF COUNT = 7\nEQUB 1\nELIF COUNT = 8\nEQUB 2\nELSE\nEQUB 3\nENDIF\nIF COUNT = 8 : EQUB 4 : ELSE : EQUB 5 : ENDIF\n";
        let assembly = assemble_beeb("t.asm", source);
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let bytes = bytes_of(&assembly);
        assert_eq!(&bytes[..4], &[0, 0, 0, 7]);
        assert_eq!(bytes[0x10], 8, "SKIPTO went on to &1910");
        assert_eq!(&bytes[0x11..0x13], &[1, 2], "mapped letters");
        assert_eq!(&bytes[0x13..0x15], b"AB", "and unmapped again");
        assert_eq!(&bytes[0x15..0x17], &[0x80, 0xE9], "BRA is the 65C02's, back to &1900");
        assert_eq!(&bytes[0x17..0x1E], &[14, 0x34, 0x12, 0, 4, 3, 8]);
        assert_eq!(&bytes[0x1E..0x20], &[1, 5]);
    }

    #[test]
    fn for_loops_count_and_step_and_scopes_keep_their_labels_apart() {
        let source = "ORG &2000\nFOR n, 0, 3 : EQUB n * n : NEXT\nFOR n, 10, 0, -5 : EQUB n : NEXT\nFOR i, 1, 2\n{\n.l LDX #i\n.w DEX : BNE w\n}\nNEXT\n{\n.l LDY #2\n.w DEY : BNE w\n{\n.l NOP\n}\n}\n";
        let assembly = assemble_beeb("t.asm", source);
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let bytes = bytes_of(&assembly);
        assert_eq!(&bytes[..4], &[0, 1, 4, 9]);
        assert_eq!(&bytes[4..7], &[10, 5, 0]);
        // Each round's own DEX: BNE goes back to its own DEX.
        assert_eq!(&bytes[7..14], &[0xA2, 1, 0xCA, 0xD0, 0xFD, 0xA2, 2]);
        assert_eq!(&bytes[14..19], &[0xCA, 0xD0, 0xFD, 0xA0, 2]);
        assert_eq!(&bytes[19..23], &[0x88, 0xD0, 0xFD, 0xEA]);
    }

    /// Names given a value in a loop belong to its round, as BeebAsm's manual has it: no "defined twice", an inner loop
    /// sees the outer's, and one of the same name outside is left alone.
    #[test]
    fn names_set_in_a_loop_are_the_rounds_own() {
        let source = "ORG &2000\nd = 99\nFOR i, 1, 3\nd = i * 10\nFOR j, 0, 1\ne = d + j\nEQUB e\nNEXT\n.here EQUB LO(here), d\nNEXT\nEQUB d\nFOR k, 1, 2 : LDA #k : BNE on : NOP : .on : NEXT\n";
        let assembly = assemble_beeb("t.asm", source);
        assert!(assembly.problems.is_empty(), "{:?}", assembly.problems);
        let expected = [10, 11, 0x02, 10, 20, 21, 0x06, 20, 30, 31, 0x0A, 30, 99, 0xA9, 1, 0xD0, 1, 0xEA, 0xA9, 2, 0xD0, 1, 0xEA];
        assert_eq!(assembly.image(0x2000, 0x2000 + expected.len() as i64), expected);
    }

    #[test]
    fn real_number_functions_fill_a_sine_table() {
        let assembly = assemble_beeb("t.asm", "ORG &2000\nFOR i, 0, 7\nEQUB 127 + 127 * SIN(i * PI / 4)\nNEXT\nEQUB INT(SQR(200)), PI * 10\n");
        assert!(assembly.ok(), "{:?}", assembly.problems);
        assert_eq!(bytes_of(&assembly), [127, 216, 254, 216, 127, 37, 0, 37, 14, 31]);
    }

    #[test]
    fn macros_run_with_their_own_labels() {
        let source = "ORG &2000\nMACRO WAIT n\n  LDX #n\n.again DEX : BNE again\nENDMACRO\nWAIT 3\nWAIT 4\n";
        let assembly = assemble_beeb("t.asm", source);
        assert!(assembly.ok(), "{:?}", assembly.problems);
        assert_eq!(bytes_of(&assembly), [0xA2, 3, 0xCA, 0xD0, 0xFD, 0xA2, 4, 0xCA, 0xD0, 0xFD]);
    }

    #[test]
    fn errors_are_at_the_lines_they_were_written_on() {
        let assembly = assemble_beeb("t.asm", "ORG &2000\nEQUB 1 : EQUB 2\n\\ comment\nFOO &10 : LDA #1\nLDA #&100\nGUARD &2008\nEQUB 0,0,0,0,0,0\nEQUB 1\nASSERT 1 = 2, \"nope\"\n");
        let lines: Vec<usize> = assembly.problems.iter().map(|p| p.line).collect();
        assert!(lines.contains(&3), "the unknown word: {:?}", assembly.problems);
        assert!(lines.contains(&4), "the value too big for a byte: {:?}", assembly.problems);
        assert!(lines.contains(&6), "the byte on the guarded address: {:?}", assembly.problems);
        assert!(assembly.problems.iter().any(|p| p.line == 8 && p.message.contains("nope")), "{:?}", assembly.problems);
    }

    #[test]
    fn save_and_the_put_files_are_what_the_disc_holds() {
        let read = |path: &Path| -> Result<Vec<u8>, String> {
            match path.file_name().and_then(|n| n.to_str()) {
                Some("data.bin") => Ok(vec![1, 2, 3]),
                Some("hello.bas") => Ok(b"10 PRINT \"HI\"\n20 END\n".to_vec()),
                Some("readme.txt") => Ok(b"one\r\ntwo\n".to_vec()),
                _ => Err("not there".into()),
            }
        };
        let source = "ORG &2000\n.start LDA #7 : RTS\n.end\nSAVE \"Main\", start, end, start\nPUTFILE \"data.bin\", \"D.Data\", &3000\nPUTBASIC \"hello.bas\", \"Hello\"\nPUTTEXT \"readme.txt\", \"README\", &FFFF\n";
        let assembly = assemble(&M6502, Path::new("t.asm"), source, &read);
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let names: Vec<&str> = assembly.beeb_files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Main", "D.Data", "Hello", "README"]);
        assert_eq!(assembly.beeb_files[0].bytes, [0xA9, 7, 0x60]);
        assert_eq!((assembly.beeb_files[0].load, assembly.beeb_files[0].exec), (0x2000, 0x2000));
        assert_eq!((assembly.beeb_files[1].bytes.as_slice(), assembly.beeb_files[1].load), (&[1u8, 2, 3][..], 0x3000));
        assert!(crate::basic_more::looks_like_bbc(&assembly.beeb_files[2].bytes));
        assert_eq!(assembly.beeb_files[3].bytes, b"one\rtwo\r");
        let disc = disc(&assembly.beeb_files, "game").unwrap();
        // Catalogue: the title, then the file count (five entries with !BOOT), and boot option 3.
        assert_eq!(disc[0x105] / 8, 5);
        assert_eq!(disc[0x106] >> 4 & 3, 3, "*OPT 4,3");
        let names: Vec<String> = (0..5).map(|i| format!("{}/{}", String::from_utf8_lossy(&disc[8 + i * 8..8 + i * 8 + 7]).trim_end(), disc[8 + i * 8 + 7] as char)).collect();
        assert!(names.contains(&"!BOOT/$".to_string()) && names.contains(&"Main/$".to_string()) && names.contains(&"Data/D".to_string()), "{names:?}");
        let boot_start = (0..5).find(|i| disc[8 + i * 8..8 + i * 8 + 5] == *b"!BOOT").map(|i| usize::from(disc[0x100 + 8 + i * 8 + 7]) | usize::from(disc[0x100 + 8 + i * 8 + 6] & 3) << 8).unwrap();
        assert_eq!(&disc[boot_start * 256..boot_start * 256 + 10], b"*RUN Main\r");
    }

    #[test]
    fn a_boot_file_of_the_source_is_kept() {
        let files = vec![File { name: "Main".into(), bytes: vec![0x60], load: 0x2000, exec: 0x2000, basic: false }, File { name: "!BOOT".into(), bytes: b"*RUN Main\r".to_vec(), load: 0, exec: 0, basic: false }];
        let disc = disc(&files, "x").unwrap();
        assert_eq!(disc[0x105] / 8, 2, "no second !BOOT is added");
    }
}

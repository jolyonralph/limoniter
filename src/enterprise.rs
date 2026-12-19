//! The Enterprise 64 and 128 (Elan, 1985): what Limoniter knows of their files, their BASIC and their system, for
//! the ep128emu core that runs them in Limoniter's window (see `retro`).
//!
//! - Files: EXOS's 16-byte module header (the EXOS 2.1 technical information, kernel chapter 10): a zero, the
//!   module's type (4 a single IS-BASIC program, 5 a new application program, the `.com` files loaded at &0100 and
//!   started there, 6 an absolute system extension), and for a program its length; ep128emu's own tapes start
//!   with eight bytes of their own, and EPTE tapes say ENTERPRISE 128K TAPE FILE at byte 128; EXDOS and IS-DOS
//!   discs are FAT12 floppies whose boot sector starts &EB &4C &90, or the PC's &EB &3C &90 with Enterprise
//!   programs on them (the signatures the core itself goes by).
//! - IS-BASIC: a program in memory is lines, each its length (the length byte and the closing zero included), its
//!   number, the indentation LIST gives it, then its statements, each &60 and the statement's number in the ROM's
//!   keyword table, and the items after it: names (&20 and their length, &40 for a string's), strings (&80, their
//!   length, the characters), numbers (&C2 and a 16-bit integer, &A2 for a line number, &C6 and a six-byte decimal
//!   float), operators (&10 to &1B) and signs (&02 to &0F for &22 to &2F). Functions and the words that go with a
//!   statement (THEN, TO, STEP) are kept as names. DATA, IMAGE, REM and ! keep the rest of the line as typed. This
//!   is how the Klive IDE's Enterprise support found IS-BASIC 2.1 keeps a program, by running its ROM (Klive's
//!   src/common/enterprise/basicTokens.ts, MIT licence, by István Novák and others): its keyword table is the
//!   ROM's, and its rules for LIST's spaces. A saved program is that, after a type 4 header.
//! - Hover help for Z80 source that looks like the Enterprise's: EXOS calls (`RST 30h` and the function number
//!   after it, with what each takes, from the EXOS 2.1 technical information), and Nick's and Dave's ports.

use crate::basic::Listing;

pub const DIALECT: &str = "IS-BASIC (Enterprise)";

/// EXOS module types Limoniter knows a file by.
pub const BASIC: u8 = 4;
/// The header that ends a file.
const END: u8 = 10;
pub const PROGRAM: u8 = 5;
pub const EXTENSION: u8 = 6;

/// The statement words, by their number: the IS-BASIC 2.1 ROM's keyword table in order (two DEFs and two IFs).
const STATEMENTS: [&str; 93] = [
    "ALLOCATE", "ASK", "AUTO", "CALL", "CAPTURE", "CASE", "CAUSE", "CLEAR", "CLOSE", "CODE", "CONTINUE", "COPY", "DATA", "DEF", "DEF", "DELETE",
    "DIM", "DISPLAY", "DO", "CHAIN", "EDIT", "ELSE", "ELSE IF", "END", "END DEF", "END HANDLER", "END IF", "END SELECT", "END WHEN", "ENVELOPE",
    "EXIT", "FOR", "GOSUB", "GOTO", "GRAPHICS", "HANDLER", "IMAGE", "IF", "IF", "INPUT", "LET", "LINE", "LIST", "LOAD", "LOOP", "MERGE", "NEW",
    "NEXT", "NUMERIC", "OPEN", "OPTION", "OK", "OUT", "PLOT", "POKE", "SPOKE", "PRINT", "PROGRAM", "RANDOMIZE", "READ", "REDIRECT", "REM",
    "RENUMBER", "RESTORE", "RETRY", "RETURN", "RUN", "SAVE", "SELECT", "SET", "SOUND", "START", "STOP", "INFO", "STRING", "TEXT", "TOGGLE",
    "TRACE", "TYPE", "VERIFY", "WHEN", "!", "LLIST", "LPRINT", "EXT", "GET", "FLUSH", "LOOK", "PING", "DATE", "TIME", "WAIT", "ON",
];

/// The statements that keep the rest of their line as typed.
const TEXT_STATEMENTS: [u8; 4] = [12, 36, 61, 81];
/// The single-line DEF and IF, and the block ones (which is which is Limoniter's own choice, as the ROM's tables
/// don't say).
const DEF_LINE: u8 = 13;
const DEF_BLOCK: u8 = 14;
const IF_BLOCK: u8 = 37;
const IF_LINE: u8 = 38;
const LET: u8 = 40;

/// The characters &22 to &2F, kept as &02 to &0F; and the operators &10 to &1B.
const OPERATORS: [&str; 12] = [":", ";", "<", "=", ">", "<>", "<=", ">=", "[", "\\", "]", "^"];

fn statement_number(word: &str) -> Option<u8> {
    STATEMENTS.iter().position(|w| *w == word).map(|n| n as u8)
}

/// What a file's EXOS header says it is: 4 an IS-BASIC program, 5 a program (`.com`), 6 a system extension; None if
/// it hasn't one Limoniter knows.
pub fn program_kind(bytes: &[u8]) -> Option<u8> {
    if bytes.len() <= 16 || bytes[0] != 0 || bytes[15] != 0 {
        return None;
    }
    match bytes[1] {
        PROGRAM | EXTENSION if bytes[4..15].iter().all(|b| *b == 0) => {
            let length = usize::from(u16::from_le_bytes([bytes[2], bytes[3]]));
            (length > 0 && length <= bytes.len() - 16).then_some(bytes[1])
        }
        BASIC if first_line(&bytes[16..]).is_some() => Some(BASIC),
        _ => None,
    }
}

/// A program's bytes as a `.com` file: the type 5 header (its length, then twelve zeros) and the code, which EXOS
/// loads at &0100 and starts there.
pub fn com_file(code: &[u8]) -> Result<Vec<u8>, String> {
    if code.len() > 0xBF00 {
        return Err(crate::i18n::tf!("The code is {} bytes; an Enterprise program goes from &0100 to &BFFF.", code.len()));
    }
    let mut out = vec![0, PROGRAM];
    out.extend((code.len() as u16).to_le_bytes());
    out.resize(16, 0);
    out.extend(code);
    Ok(out)
}

/// Whether bytes are an Enterprise tape: ep128emu's own, or an EPTE file.
pub fn is_tape(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x02, 0x75, 0xCD, 0x72, 0x1C, 0x44, 0x51, 0x26]) || bytes.get(128..160) == Some(b"ENTERPRISE 128K TAPE FILE       ".as_slice())
}

/// Whether a disc image is an EXDOS or IS-DOS disc: its boot sector starts &EB &4C &90, or &EB &3C &90 (as a PC's
/// does) with an Enterprise program in its root folder.
pub fn is_disk(bytes: &[u8]) -> bool {
    if bytes.len() < 160 * 1024 || !bytes.len().is_multiple_of(512) || bytes.get(11..13) != Some(&[0, 2][..]) {
        return false;
    }
    if bytes.starts_with(&[0xEB, 0x4C, 0x90]) {
        return true;
    }
    bytes.starts_with(&[0xEB, 0x3C, 0x90]) && root_files(bytes).iter().any(|(_, first)| program_kind(first).is_some())
}

/// A FAT12 floppy's root folder: each file's name and its first cluster's bytes.
fn root_files(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let word = |at: usize| usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let (per_cluster, reserved, fats, entries, per_fat) = (usize::from(bytes[13]).max(1), word(14), usize::from(bytes[16]), word(17), word(22));
    let root = (reserved + fats * per_fat) * 512;
    let data = root + entries * 32;
    let mut files = Vec::new();
    for n in 0..entries.min(224) {
        let Some(entry) = bytes.get(root + n * 32..root + n * 32 + 32) else { break };
        if entry[0] == 0 {
            break;
        }
        if entry[0] == 0xE5 || entry[11] & 0x18 != 0 {
            continue;
        }
        let name = String::from_utf8_lossy(&entry[..11]).to_string();
        let cluster = usize::from(u16::from_le_bytes([entry[26], entry[27]]));
        let at = data + cluster.saturating_sub(2) * per_cluster * 512;
        if let Some(first) = bytes.get(at..at + 512) {
            files.push((name, first.to_vec()));
        }
    }
    files
}

// ---------- IS-BASIC ----------

/// Where a run of lines starts in a saved program's bytes after its header: at once, or a little after (a program's
/// own few bytes of header before them).
fn first_line(bytes: &[u8]) -> Option<usize> {
    (0..48.min(bytes.len())).find(|at| {
        let (lines, whole) = lines(&bytes[*at..]);
        whole && !lines.is_empty()
    })
}

/// A program's lines from its bytes: each one's number, indentation and statements; and whether they ran to a
/// zero length rather than breaking off.
fn lines(bytes: &[u8]) -> (Vec<(u16, u8, &[u8])>, bool) {
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let Some(&length) = bytes.get(at) else { return (out, false) };
        if length == 0 {
            return (out, true);
        }
        let length = usize::from(length);
        if length < 5 || at + length > bytes.len() || bytes[at + length - 1] != 0 {
            return (out, false);
        }
        out.push((u16::from_le_bytes([bytes[at + 1], bytes[at + 2]]), bytes[at + 3] & 0x7F, &bytes[at + 4..at + length - 1]));
        at += length;
    }
}

/// A six-byte decimal float as LIST shows it: ten digits d.ddddddddd in five bytes of BCD, the last first, then
/// the power of ten plus &40, its top bit the sign.
fn float_text(bytes: &[u8]) -> String {
    let digits: String = (0..5).rev().flat_map(|i| [bytes[i] >> 4, bytes[i] & 15]).map(|d| char::from(b'0' + d.min(9))).collect();
    let significant = digits.trim_end_matches('0');
    if significant.is_empty() {
        return "0".into();
    }
    let sign = if bytes[5] & 0x80 != 0 { "-" } else { "" };
    let exponent = i32::from(bytes[5] & 0x7F) - 0x40;
    if (0..=9).contains(&exponent) {
        let whole_digits = exponent as usize + 1;
        let whole: String = format!("{significant:0<whole_digits$}").chars().take(whole_digits).collect();
        let fraction = significant.get(whole_digits..).unwrap_or_default();
        return format!("{sign}{whole}{}", if fraction.is_empty() { String::new() } else { format!(".{fraction}") });
    }
    if exponent < 0 && (-exponent - 1) as usize + significant.len() <= 10 {
        return format!("{sign}.{}{significant}", "0".repeat((-exponent - 1) as usize));
    }
    let mantissa = if significant.len() > 1 { format!("{}.{}", &significant[..1], &significant[1..]) } else { significant.to_string() };
    format!("{sign}{mantissa}E{}{:02}", if exponent < 0 { "-" } else { "" }, exponent.abs())
}

/// A number as a six-byte decimal float.
fn float_bytes(value: f64) -> [u8; 6] {
    if value == 0.0 {
        return [0, 0, 0, 0, 0, 0x40];
    }
    let text = format!("{:.9e}", value.abs());
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|d| d - b'0').collect();
    let mut out = [0u8; 6];
    for (n, pair) in digits.chunks(2).enumerate() {
        out[4 - n] = pair[0] << 4 | pair.get(1).copied().unwrap_or(0);
    }
    let power: i32 = exponent.parse().unwrap_or(0);
    out[5] = (0x40 + power.clamp(-0x40, 0x3F)) as u8 | if value < 0.0 { 0x80 } else { 0 };
    out
}

/// One line's statements as LIST shows them: a space after a statement word, and between an item that ends a word
/// and one that starts one.
fn line_text(body: &[u8]) -> String {
    #[derive(PartialEq)]
    enum Last {
        Other,
        Word,
        Keyword,
    }
    let mut text = String::new();
    let mut last = Last::Other;
    let mut put = |text: &mut String, item: &str, starts_word: bool, kind: Last| {
        if last == Last::Keyword || (last == Last::Word && starts_word) {
            text.push(' ');
        }
        text.push_str(item);
        last = kind;
    };
    let char_of = |b: u8| if (0x20..0x7F).contains(&b) { char::from(b).to_string() } else { format!("{{${b:02x}}}") };
    let mut p = 0;
    while p < body.len() {
        let code = body[p];
        match code {
            0x00 => break,
            0x01 => {
                put(&mut text, "!", true, Last::Other);
                text.extend(body[p + 1..].iter().map(|b| char_of(*b)));
                break;
            }
            0x02..=0x0F => {
                put(&mut text, &char::from(code + 0x20).to_string(), matches!(code, 0x02 | 0x03), if code == 0x09 { Last::Word } else { Last::Other });
                p += 1;
            }
            0x10..=0x1F => {
                put(&mut text, OPERATORS.get(usize::from(code - 0x10)).copied().unwrap_or("?"), false, Last::Other);
                p += 1;
            }
            0x20..=0x5F => {
                let length = usize::from(code & 0x1F);
                let name: String = body.get(p + 1..p + 1 + length).unwrap_or_default().iter().map(|b| char_of(*b)).collect();
                put(&mut text, &name, true, Last::Word);
                p += 1 + length;
            }
            0x60..=0x7F => {
                let token = body.get(p + 1).copied().unwrap_or(0xFF);
                p += 2;
                let word = STATEMENTS.get(usize::from(token)).map_or_else(|| format!("{{token {token:02x}}}"), |w| w.to_string());
                if TEXT_STATEMENTS.contains(&token) {
                    put(&mut text, &word, true, Last::Other);
                    text.extend(body.get(p..).unwrap_or_default().iter().map(|b| char_of(*b)));
                    break;
                }
                put(&mut text, &word, true, Last::Keyword);
            }
            0x80..=0x9F => {
                let length = usize::from(body.get(p + 1).copied().unwrap_or(0));
                let inside: String = body.get(p + 2..p + 2 + length).unwrap_or_default().iter().map(|b| if *b == b'"' { "\"\"".to_string() } else { char_of(*b) }).collect();
                put(&mut text, &format!("\"{inside}\""), true, Last::Word);
                p += 2 + length;
            }
            0xA0..=0xDF => {
                let size = usize::from(code & 0x1F);
                let value = match body.get(p + 1..p + 1 + size) {
                    Some(b) if size == 2 => i16::from_le_bytes([b[0], b[1]]).to_string(),
                    Some(b) if size == 6 => float_text(b),
                    _ => "?".into(),
                };
                put(&mut text, &value, true, Last::Word);
                p += 1 + size;
            }
            _ => {
                put(&mut text, &char_of(code), false, Last::Other);
                p += 1;
            }
        }
    }
    text
}

/// Lists a program from its lines' bytes, as LIST shows them (with the line number first, as other listings).
pub fn list_program(bytes: &[u8]) -> Listing {
    let mut listing = Listing { dialect: DIALECT, ..Listing::default() };
    let (found, whole) = lines(bytes);
    for (number, indent, body) in &found {
        listing.lines.push(format!("{number} {}{}", "  ".repeat(usize::from(*indent)), line_text(body)));
    }
    if found.is_empty() {
        listing.notes.push(crate::i18n::tr("No IS-BASIC lines were found in this file.").into());
    } else if !whole {
        let last = found.last().map_or(0, |l| l.0);
        listing.notes.push(crate::i18n::tf!("The program is damaged after line {last}, so the listing stops there."));
    }
    listing
}

/// Lists a saved IS-BASIC program (a type 4 file).
pub fn list_bas(bytes: &[u8]) -> Listing {
    let start = 16 + bytes.get(16..).and_then(first_line).unwrap_or(0);
    list_program(bytes.get(start..).unwrap_or_default())
}

/// A program's lines as a saved IS-BASIC file, laid out as IS-BASIC 2.1 saves one: a type 4 header with the program's
/// length, the program (its lines and the zero that ends them, as `tokenise` gives it), then an empty header of type
/// 10, which ends the file. Without that last header IS-BASIC loads nothing, and doesn't say so.
pub fn bas_file(program: &[u8]) -> Vec<u8> {
    let mut out = vec![0, BASIC];
    out.extend((program.len() as u16).to_le_bytes());
    out.resize(16, 0);
    out.extend(program);
    out.extend([0, END]);
    out.resize(out.len() + 14, 0);
    out
}

/// The words after which a number is a line number.
const LINE_NUMBER_WORDS: [&str; 14] = ["GOTO", "GOSUB", "THEN", "ELSE", "RUN", "RESTORE", "LIST", "LLIST", "DELETE", "EDIT", "RENUMBER", "AUTO", "RETRY", "CONTINUE"];
/// The statements in which TO is followed by a line number (LIST 10 TO 50), not a value (FOR I=1 TO 10).
const TO_LINES: [&str; 3] = ["LIST", "LLIST", "DELETE"];

/// The statement words that open a block, and those that close one, for LIST's indentation.
const OPENS: [&str; 6] = ["FOR", "DO", "SELECT", "WHEN", "HANDLER", "DEF"];
const CLOSES: [&str; 7] = ["NEXT", "LOOP", "END IF", "END DEF", "END SELECT", "END WHEN", "END HANDLER"];

/// The statement word a text starts with, if any: the longest that matches, a whole word (or two).
fn statement_at(text: &[char]) -> Option<(&'static str, usize)> {
    let mut best: Option<(&'static str, usize)> = None;
    for word in STATEMENTS {
        let mut at = 0;
        let mut ok = true;
        for (n, part) in word.split(' ').enumerate() {
            if n > 0 {
                let spaces = text[at..].iter().take_while(|c| **c == ' ').count();
                if spaces == 0 {
                    ok = false;
                    break;
                }
                at += spaces;
            }
            let here: String = text.get(at..at + part.len()).unwrap_or_default().iter().map(|c| c.to_ascii_uppercase()).collect();
            if here != part {
                ok = false;
                break;
            }
            at += part.len();
        }
        let whole = text.get(at).is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == '_' || *c == '$'));
        if ok && whole && best.is_none_or(|(w, _)| word.len() > w.len()) {
            best = Some((word, at));
        }
    }
    best
}

/// Tokenises a listing into IS-BASIC's lines, the program's end (a zero) after them.
pub fn tokenise<S: AsRef<str>>(source: &[S]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut previous: Option<u32> = None;
    let mut depth: i32 = 0;
    for (index, line) in source.iter().enumerate() {
        let trimmed = line.as_ref().trim();
        if trimmed.is_empty() {
            continue;
        }
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        let number: u32 = trimmed[..digits].parse().ok().filter(|n| (1..=32767).contains(n)).ok_or_else(|| crate::i18n::tf!("Line {} doesn't start with a line number from 1 to 32767.", index + 1))?;
        if previous.is_some_and(|p| number <= p) {
            return Err(crate::i18n::tf!("Line {}: line numbers have to go up, and {number} comes after {}.", index + 1, previous.unwrap_or(0)));
        }
        previous = Some(number);
        let text: Vec<char> = trimmed[digits..].trim_start().chars().collect();
        if let Some(c) = text.iter().find(|c| !c.is_ascii() || c.is_ascii_control()) {
            return Err(crate::i18n::tf!("Line {} has a character IS-BASIC hasn't: {c:?}.", index + 1));
        }
        let (body, first, block_if) = statements(&text).map_err(|problem| crate::i18n::tf!("Line {}: {problem}", index + 1))?;
        if CLOSES.contains(&first.as_str()) || matches!(first.as_str(), "ELSE" | "ELSE IF" | "CASE") {
            depth = (depth - 1).max(0);
        }
        let indent = depth as u8;
        if matches!(first.as_str(), "ELSE" | "ELSE IF" | "CASE") {
            depth += 1;
        }
        let opens_block = (OPENS.contains(&first.as_str()) && !(first == "DEF" && body.contains(&0x13)) && !(first == "FOR" && body.windows(2).any(|w| w == [0x60, statement_number("NEXT").unwrap_or(0)]))) || block_if;
        if opens_block {
            depth += 1;
        }
        let length = body.len() + 5;
        if length > 255 {
            return Err(crate::i18n::tf!("Line {} is too long for IS-BASIC: {length} bytes once tokenised, and a line can have 255.", index + 1));
        }
        out.push(length as u8);
        out.extend((number as u16).to_le_bytes());
        out.push(indent);
        out.extend(body);
        out.push(0);
    }
    out.push(0);
    Ok(out)
}

/// A line's statements as IS-BASIC keeps them; the first statement's word (or LET), and whether the line opens a
/// block IF.
fn statements(text: &[char]) -> Result<(Vec<u8>, String, bool), String> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut first: Option<String> = None;
    let mut block_if = false;
    let mut start_statement = true;
    // The last item put: a statement word, a name (by its text), or something else; and whether numbers after it
    // are line numbers.
    let mut last_word: Option<String> = None;
    let mut line_numbers = false;
    let mut statement = String::new();
    while at < text.len() {
        let c = text[at];
        if c == ' ' {
            at += 1;
            continue;
        }
        if start_statement {
            start_statement = false;
            let (word, length) = statement_at(&text[at..]).unwrap_or(("LET", 0));
            let mut token = statement_number(word).unwrap_or(LET);
            if word == "DEF" {
                token = if text[at..].contains(&'=') { DEF_LINE } else { DEF_BLOCK };
            }
            if word == "IF" {
                let rest: String = text[at..].iter().collect::<String>().to_ascii_uppercase();
                let ends_with_then = rest.trim_end().ends_with("THEN");
                block_if = ends_with_then;
                token = if ends_with_then { IF_BLOCK } else { IF_LINE };
            }
            first.get_or_insert_with(|| word.to_string());
            statement = word.to_string();
            out.extend([0x60, token]);
            at += length;
            if TEXT_STATEMENTS.contains(&token) {
                out.extend(text[at..].iter().map(|c| *c as u8));
                return Ok((out, first.unwrap_or_default(), block_if));
            }
            line_numbers = LINE_NUMBER_WORDS.contains(&word);
            last_word = Some(word.to_string());
            continue;
        }
        match c {
            '!' => {
                out.push(0x01);
                out.extend(text[at + 1..].iter().map(|c| *c as u8));
                break;
            }
            '"' => {
                let mut inside = Vec::new();
                let mut p = at + 1;
                loop {
                    match text.get(p) {
                        None => return Err(crate::i18n::tr("a string isn't closed.").into()),
                        Some('"') if text.get(p + 1) == Some(&'"') => {
                            inside.push(b'"');
                            p += 2;
                        }
                        Some('"') => break,
                        Some(c) => {
                            inside.push(*c as u8);
                            p += 1;
                        }
                    }
                }
                if inside.len() > 254 {
                    return Err(crate::i18n::tr("a string is too long.").into());
                }
                out.extend([0x80, inside.len() as u8]);
                out.extend(inside);
                at = p + 1;
                line_numbers = false;
            }
            ':' => {
                out.push(0x10);
                at += 1;
                start_statement = true;
                line_numbers = false;
            }
            c if c.is_ascii_digit() || (c == '.' && text.get(at + 1).is_some_and(char::is_ascii_digit)) => {
                let mut p = at;
                while text.get(p).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                    p += 1;
                }
                if text.get(p).is_some_and(|c| c.eq_ignore_ascii_case(&'e')) && text.get(p + 1).is_some_and(|c| c.is_ascii_digit() || *c == '-' || *c == '+') {
                    p += 2;
                    while text.get(p).is_some_and(char::is_ascii_digit) {
                        p += 1;
                    }
                }
                let digits: String = text[at..p].iter().collect();
                let value: f64 = digits.parse().map_err(|_| crate::i18n::tf!("{digits} isn't a number IS-BASIC reads."))?;
                if value.fract() == 0.0 && value <= 32767.0 && !digits.contains(['.', 'e', 'E']) {
                    out.push(if line_numbers { 0xA2 } else { 0xC2 });
                    out.extend((value as i16).to_le_bytes());
                } else {
                    out.push(0xC6);
                    out.extend(float_bytes(value));
                }
                at = p;
            }
            c if c.is_ascii_alphabetic() => {
                let mut p = at;
                while text.get(p).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_') {
                    p += 1;
                }
                let string = text.get(p) == Some(&'$');
                if string {
                    p += 1;
                }
                let name: String = text[at..p].iter().map(|c| c.to_ascii_uppercase()).collect();
                if name.len() > 31 {
                    return Err(crate::i18n::tf!("{name} is longer than IS-BASIC's names can be."));
                }
                // A statement after THEN is a statement; after ELSE IS-BASIC keeps it as a name.
                if last_word.as_deref() == Some("THEN")
                    && let Some((word, length)) = statement_at(&text[at..])
                {
                    let token = statement_number(word).unwrap_or(LET);
                    out.extend([0x60, token]);
                    at += length;
                    if TEXT_STATEMENTS.contains(&token) {
                        out.extend(text[at..].iter().map(|c| *c as u8));
                        break;
                    }
                    line_numbers = LINE_NUMBER_WORDS.contains(&word);
                    last_word = Some(word.to_string());
                    continue;
                }
                out.push(if string { 0x40 } else { 0x20 } | name.len() as u8);
                out.extend(name.bytes());
                line_numbers = LINE_NUMBER_WORDS.contains(&name.as_str()) || (name == "TO" && TO_LINES.contains(&statement.as_str()));
                last_word = Some(name);
                at = p;
                continue;
            }
            _ => {
                let two: String = text[at..text.len().min(at + 2)].iter().collect();
                let (code, length) = match two.as_str() {
                    "<>" | "><" => (0x15, 2),
                    "<=" | "=<" => (0x16, 2),
                    ">=" | "=>" => (0x17, 2),
                    _ => match c {
                        ';' => (0x11, 1),
                        '<' => (0x12, 1),
                        '=' => (0x13, 1),
                        '>' => (0x14, 1),
                        '[' => (0x18, 1),
                        '\\' => (0x19, 1),
                        ']' => (0x1A, 1),
                        '^' => (0x1B, 1),
                        '#'..='/' => (c as u8 - 0x20, 1),
                        _ => return Err(crate::i18n::tf!("IS-BASIC has no use for {c:?} here.")),
                    },
                };
                out.push(code);
                at += length;
                if code != 0x0C {
                    line_numbers = false;
                }
            }
        }
        last_word = None;
    }
    Ok((out, first.unwrap_or_default(), block_if))
}

/// File, New as, Enterprise program (Z80): a new application program that opens a text page and the keyboard
/// through EXOS, says what it is, and waits for a key.
pub const STARTER: &str = "; machine: Enterprise
; A new application program (.com): EXOS loads it at $0100 and starts it there.
; It opens a 40-column text page and the keyboard, writes a line and waits for a key.
        org $0100
start:  ld sp,$0100         ; a stack of its own first, before any interrupt
        ld bc,$0116         ; EXOS variable 22, MODE_VID: written
        ld d,0              ; hardware text, 40 columns
        rst 30h
        db 16
        ld bc,$0118         ; 24, X_SIZ_VID
        ld d,40
        rst 30h
        db 16
        ld bc,$0119         ; 25, Y_SIZ_VID
        ld d,24
        rst 30h
        db 16
        ld a,1              ; channel 1: the video page
        ld de,video
        rst 30h
        db 1                ; open channel
        ld a,1
        ld bc,$0101         ; special function 1: display the page from its first row
        ld de,$1801         ; 24 rows, at the screen's first row
        rst 30h
        db 11
        ld a,2              ; channel 2: the keyboard
        ld de,keyboard
        rst 30h
        db 1
        ld a,1
        ld bc,said_end-said
        ld de,said
        rst 30h
        db 8                ; write block
        ld a,2
        rst 30h
        db 5                ; read character: waits for a key
        ld c,$80            ; a cold reset, back to the start
        rst 30h
        db 0
video:  db 6,\"VIDEO:\"
keyboard: db 9,\"KEYBOARD:\"
said:   db \"Hello from Limoniter's Z80 assembler\"
said_end:
";

// ---------- EXOS and the chips, for hover ----------

/// EXOS's functions, called with RST 30h and the function's number after it: its name and what it takes.
const EXOS_CALLS: [(u8, &str, &str); 33] = [
    (0, "System reset", "C: what to reset (bit 4 the devices, 5 relink them, 6 free the user's segments, 7 a cold start)"),
    (1, "Open channel", "A: the channel; DE: the device or file name (its length first)"),
    (2, "Create channel", "A: the channel; DE: the name (its length first)"),
    (3, "Close channel", "A: the channel"),
    (4, "Destroy channel", "A: the channel"),
    (5, "Read character", "A: the channel; gives the character in B"),
    (6, "Read block", "A: the channel; BC: how many; DE: where to; gives in BC how many weren't read"),
    (7, "Write character", "A: the channel; B: the character"),
    (8, "Write block", "A: the channel; BC: how many; DE: from where"),
    (9, "Channel read status", "A: the channel; gives in C 0 for ready, 1 not ready, FFh at its end"),
    (10, "Set and read channel status", "A: the channel; C: the flags to write; gives the flags read in C"),
    (11, "Special function", "A: the channel; B: the function (the video's display, the sound's envelope...)"),
    (16, "Read, write or toggle an EXOS variable", "B: 0 read, 1 write, 2 toggle; C: the variable's number; D: the value; gives the value in D"),
    (17, "Capture channel", "A: the main channel; C: the one to capture"),
    (18, "Redirect channel", "A: the main channel; C: the one to send it to"),
    (19, "Set default device name", "DE: the name; C: the device type"),
    (20, "Return system status", "DE: where to put the status; gives the version in B"),
    (21, "Link device", "DE: the device's descriptor; BC: the RAM it needs"),
    (22, "Read EXOS boundary", "gives the shared segment in C and the boundary in DE"),
    (23, "Set user boundary", "DE: the offset"),
    (24, "Allocate segment", "gives the segment in C and the EXOS boundary in DE"),
    (25, "Free segment", "C: the segment"),
    (26, "Scan system extensions", "DE: the command string"),
    (27, "Allocate channel buffer", "DE: the amount in one segment; BC: across segments; gives the buffer in IX"),
    (28, "Explain error code", "A: the error code; DE: where to put the words"),
    (29, "Load module", "A: the channel; DE: 16 bytes for the module's header; gives its type in B"),
    (30, "Load relocatable module", "A: the channel; DE: where to load it"),
    (31, "Set time", "C: hours, D: minutes, E: seconds, in BCD"),
    (32, "Read time", "gives C: hours, D: minutes, E: seconds, in BCD"),
    (33, "Set date", "C: the year, D: the month, E: the day, in BCD"),
    (34, "Read date", "gives C: the year, D: the month, E: the day, in BCD"),
    (12, "(not an EXOS function)", ""),
    (13, "(not an EXOS function)", ""),
];

/// Nick's and Dave's ports: Nick (the video chip) at &80 to &83, Dave (sound, memory paging, interrupts and the
/// keyboard) at &A0 to &BF.
fn port_about(port: u8) -> Option<String> {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    Some(match port {
        0x80 => tr("Nick: FIXBIAS, the top five bits of the colours of palette entries 8 to 15."),
        0x81 => tr("Nick: the border's colour (green, red and blue bits as GRBGRBGR)."),
        0x82 => tr("Nick: the line parameter table's address, its low byte (bits 4 to 11 of the address)."),
        0x83 => tr("Nick: the line parameter table's address, its high bits, and bits 6 and 7 to load it (a 0 then a 1) and to start the clock."),
        0xA0..=0xA5 => crate::i18n::tf!("Dave: tone channel {}'s frequency, its {} byte (12 bits; the high byte also has the ring modulation, high-pass and polynomial bits).", (port - 0xA0) / 2, if port.is_multiple_of(2) { crate::i18n::tr("low") } else { crate::i18n::tr("high") }),
        0xA6 => tr("Dave: the noise channel's control (its clock, polynomial counter and filters)."),
        0xA7 => tr("Dave: sync, the interrupt's rate (1 kHz, 50 Hz, tone 0 or 1) and the D/A mode for each side."),
        0xA8..=0xAA => crate::i18n::tf!("Dave: tone channel {}'s volume on the left (0 to 63).", port - 0xA8),
        0xAB => tr("Dave: the noise channel's volume on the left (0 to 63)."),
        0xAC..=0xAE => crate::i18n::tf!("Dave: tone channel {}'s volume on the right (0 to 63).", port - 0xAC),
        0xAF => tr("Dave: the noise channel's volume on the right (0 to 63)."),
        0xB0..=0xB3 => crate::i18n::tf!("Dave: the page in the Z80's segment {} (&{:04X} to &{:04X}): 0 and 1 the EXOS ROM, FCh to FFh the video RAM.", port - 0xB0, u32::from(port - 0xB0) * 0x4000, u32::from(port - 0xB0) * 0x4000 + 0x3FFF),
        0xB4 => tr("Dave: the interrupts, enabled and cleared (written), and which are waiting (read)."),
        0xB5 => tr("Dave: the keyboard's row to read (0 to 9, written) and the row's keys (read); the printer's strobe."),
        0xB6 => tr("Dave: the external joysticks and the printer (read); the printer's data (written)."),
        0xB7 => tr("Dave: the serial and network lines, and the tape's remote controls."),
        0xBF => tr("Dave: the system's settings: the RAM's wait states and the clock (8 or 12 MHz for Dave's timing)."),
        _ => return None,
    })
}

/// What EXOS function a number is, for hover.
fn call_about(number: i64) -> String {
    match EXOS_CALLS.iter().find(|(n, ..)| i64::from(*n) == number) {
        Some((n, name, takes)) if !takes.is_empty() => crate::i18n::tf!("EXOS {n}: {}. {}.", crate::i18n::tr(name), crate::i18n::tr(takes)),
        _ => crate::i18n::tf!("EXOS {number}: not one of EXOS 2.1's functions."),
    }
}

/// What Z80 source for the Enterprise does with EXOS and the chips, for hover.
#[derive(Clone, Debug, Default)]
pub struct Source {
    /// Whether it's the Enterprise's: it says so, or calls EXOS (RST 30h and a byte after it).
    pub enterprise: bool,
    /// Each line's mnemonic and operands, in small letters.
    lines: Vec<(String, Vec<String>)>,
    symbols: std::collections::HashMap<String, i64>,
}

/// A Z80 number or symbol, as the assemblers write them.
fn number(text: &str, symbols: &std::collections::HashMap<String, i64>) -> Option<i64> {
    let t = text.trim().trim_start_matches('(').trim_end_matches(')').trim();
    let lower = t.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('$').or_else(|| lower.strip_prefix("0x")).or_else(|| lower.strip_prefix('&')).or_else(|| lower.strip_prefix('#')) {
        return i64::from_str_radix(hex, 16).ok();
    }
    if let Some(hex) = lower.strip_suffix('h').filter(|h| h.starts_with(|c: char| c.is_ascii_digit())) {
        return i64::from_str_radix(hex, 16).ok();
    }
    lower.parse().ok().or_else(|| symbols.get(&lower).copied())
}

/// Says whether a text names the Enterprise as its machine, as `; machine: Enterprise` does.
pub fn says_enterprise<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    lines.take(30).any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains("machine:") && (l.contains("enterprise") || l.contains("ep128") || l.contains("ep64"))
    })
}

impl Source {
    pub fn scan(text: &str, assembly: Option<&crate::asm::Assembly>) -> Source {
        let mut source = Source { enterprise: says_enterprise(text.lines()), ..Source::default() };
        if let Some(assembly) = assembly {
            source.symbols = assembly.symbols.iter().map(|(k, v)| (k.to_ascii_lowercase(), *v)).collect();
        }
        for raw in text.lines() {
            let code = raw.split(';').next().unwrap_or_default();
            // A label first (in the first column, or ending with a colon) is left out.
            let code = if !raw.starts_with([' ', '\t']) { code.split_once([' ', '\t']).map_or("", |(_, rest)| rest) } else { code };
            let code = code.trim();
            let (mnemonic, operands) = code.split_once([' ', '\t']).unwrap_or((code, ""));
            let operands: Vec<String> = if operands.trim().is_empty() { Vec::new() } else { operands.split(',').map(|o| o.trim().to_ascii_lowercase()).collect() };
            source.lines.push((mnemonic.to_ascii_lowercase(), operands));
        }
        let calls = (0..source.lines.len()).filter(|n| source.exos_call(*n).is_some()).count();
        source.enterprise |= calls > 0;
        source
    }

    /// The EXOS function an `rst 30h` on this line calls (the byte after it), if it is one.
    fn exos_call(&self, line: usize) -> Option<i64> {
        let (mnemonic, operands) = self.lines.get(line)?;
        if mnemonic != "rst" || !operands.first().is_some_and(|o| matches!(number(o, &self.symbols), Some(0x30))) {
            return None;
        }
        let (next, values) = self.lines.get(line + 1)?;
        if !matches!(next.as_str(), "db" | "defb" | "byte" | ".db" | ".byte") {
            return None;
        }
        number(values.first()?, &self.symbols)
    }

    /// What's under the cursor: an EXOS call (on its RST 30h, or the byte after it), or a port of Nick's or Dave's
    /// written or read.
    pub fn describe(&self, line: usize, _text: &str, _col: usize) -> Option<String> {
        if !self.enterprise {
            return None;
        }
        if let Some(call) = self.exos_call(line) {
            return Some(call_about(call));
        }
        if line > 0
            && let Some(call) = self.exos_call(line - 1)
        {
            return Some(call_about(call));
        }
        let (mnemonic, operands) = self.lines.get(line)?;
        let port = match mnemonic.as_str() {
            "out" => operands.first(),
            "in" => operands.get(1),
            _ => None,
        }?;
        if port.contains("(c)") {
            // The port in C: look back for where C was loaded.
            for n in (line.saturating_sub(8)..line).rev() {
                let (m, o) = &self.lines[n];
                if m == "ld" && o.first().map(String::as_str) == Some("c") {
                    return port_about(number(o.get(1)?, &self.symbols)? as u8);
                }
                if m == "ld" && o.first().map(String::as_str) == Some("bc") {
                    return port_about((number(o.get(1)?, &self.symbols)? & 0xFF) as u8);
                }
            }
            return None;
        }
        port_about(number(port, &self.symbols)? as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_basic_tokenises_and_lists_back() {
        let source = ["100 PROGRAM \"Rays.bas\"", "110 GRAPHICS HIRES 4", "120 FOR I=0 TO 1279 STEP 40", "130   SET INK 1+MOD(I/40,3)", "140   PLOT 640,360;I,0", "150 NEXT", "160 IF X>2.5 THEN GOTO 100", "170 PRINT \"Say \"\"hi\"\"\";A$ ! a comment", "180 REM Kept as typed: 1+2", "190 LET X=-1.25E-12"];
        let program = tokenise(&source).unwrap();
        // 100 PROGRAM "Rays.bas": its length, number, indentation, then PROGRAM and the string.
        assert_eq!(&program[..6], &[program[0], 100, 0, 0, 0x60, 57]);
        assert_eq!(&program[6..8], &[0x80, 8]);
        let listing = list_program(&program);
        assert_eq!(listing.dialect, DIALECT);
        assert_eq!(listing.lines[0], "100 PROGRAM \"Rays.bas\"");
        assert_eq!(listing.lines[1], "110 GRAPHICS HIRES 4");
        assert_eq!(listing.lines[2], "120 FOR I=0 TO 1279 STEP 40");
        assert_eq!(listing.lines[3], "130   SET INK 1+MOD(I/40,3)", "indented inside FOR");
        assert_eq!(listing.lines[4], "140   PLOT 640,360;I,0");
        assert_eq!(listing.lines[5], "150 NEXT");
        assert_eq!(listing.lines[6], "160 IF X>2.5 THEN GOTO 100");
        assert_eq!(listing.lines[7], "170 PRINT \"Say \"\"hi\"\"\";A$ ! a comment");
        assert_eq!(listing.lines[8], "180 REM Kept as typed: 1+2");
        assert_eq!(listing.lines[9], "190 LET X=-1.25E-12");
        assert_eq!(tokenise(&listing.lines).unwrap(), program, "listed lines tokenise back");
        // The line number after GOTO is kept as one; the value after FOR's TO isn't.
        assert!(program.windows(3).any(|w| w == [0xA2, 100, 0]));
        assert!(program.windows(3).any(|w| w == [0xC2, 0xFF, 0x04]), "1279");
        // A saved file has the type 4 header, and lists.
        let file = bas_file(&program);
        assert_eq!(program_kind(&file), Some(BASIC));
        assert_eq!(list_bas(&file).lines, listing.lines);
        // Byte for byte as IS-BASIC 2.1 saved this line to a disc, run in ep128emu on 19 December 2026.
        let mut saved = vec![0, 4, 0x11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 30, 0, 0, 0x60, 0x38, 0x21, 0x49, 0, 7, 40, 0, 0, 0x60, 0x2F, 0, 0, 0, 10];
        saved.resize(49, 0);
        assert_eq!(bas_file(&tokenise(&["30 PRINT I", "40 NEXT"]).unwrap()), saved);
        assert_eq!(list_bas(&saved).lines, ["30 PRINT I", "40 NEXT"]);
        assert!(list_bas(&saved).notes.is_empty());
        assert!(tokenise(&["10 PRINT 1", "5 PRINT 2"]).unwrap_err().contains("go up"));
        assert!(tokenise(&["10 PRINT \"open"]).unwrap_err().contains("closed"));
    }

    #[test]
    fn floats_are_ten_digits_of_bcd() {
        for (value, text) in [(2.5, "2.5"), (0.5, ".5"), (-1.25e-12, "-1.25E-12"), (123456.75, "123456.75"), (1e15, "1E15")] {
            assert_eq!(float_text(&float_bytes(value)), text);
        }
        assert_eq!(float_bytes(2.5), [0, 0, 0, 0, 0x25, 0x40]);
    }

    #[test]
    fn exos_programs_tapes_and_discs_are_told_apart() {
        let com = com_file(&[0x31, 0x00, 0x01, 0xC9]).unwrap();
        assert_eq!(&com[..4], &[0, 5, 4, 0]);
        assert_eq!(program_kind(&com), Some(PROGRAM));
        assert_eq!(program_kind(&[0u8; 40]), None);
        assert_eq!(program_kind(b"\x00\x05not really a header at all"), None);
        assert!(is_tape(&[0x02, 0x75, 0xCD, 0x72, 0x1C, 0x44, 0x51, 0x26, 0]));
        // A Spectrum tape, a TRS-80 tape and an MSX one are none of these.
        let spectrum = crate::basic::spectrum_tape(&crate::basic::tokenise_spectrum(&["10 PRINT 1"], crate::basic::ZxDialect::Spectrum).unwrap(), "s", None);
        for other in [spectrum, vec![0x55; 300], vec![0x1F, 0xA6, 0xDE, 0xBA, 0xCC, 0x13, 0x7D, 0x74]] {
            assert!(!is_tape(&other) && program_kind(&other).is_none() && !is_disk(&other));
        }
        // A 720K FAT12 disc: EXDOS's own boot sector is enough; a PC-style one needs a program of the Enterprise's.
        let mut disc = vec![0u8; 737_280];
        disc[..3].copy_from_slice(&[0xEB, 0x3C, 0x90]);
        disc[11..13].copy_from_slice(&[0, 2]);
        disc[13] = 2;
        disc[14] = 1;
        disc[16] = 2;
        disc[17] = 112;
        disc[22] = 3;
        assert!(!is_disk(&disc), "a PC floppy");
        let root = (1 + 2 * 3) * 512;
        disc[root..root + 11].copy_from_slice(b"HELLO   COM");
        disc[root + 26] = 2;
        let data = root + 112 * 32;
        disc[data..data + com.len()].copy_from_slice(&com);
        assert!(is_disk(&disc), "with an EXOS program on it");
        disc[1] = 0x4C;
        assert!(is_disk(&disc));
    }

    #[test]
    fn exos_calls_and_ports_are_described_in_enterprise_source() {
        let text = "; machine: Enterprise\n        ld a,1\n        ld de,name\n        rst 30h\n        db 1\n        out (0b3h),a\n        ld c,81h\n        out (c),a\n        rst $30\n        defb 40\nname:   db 3,\"KEY\"";
        let source = Source::scan(text, None);
        assert!(source.enterprise);
        assert!(source.describe(3, "", 0).unwrap().contains("Open channel"));
        assert!(source.describe(4, "", 0).unwrap().contains("Open channel"), "on the byte after it too");
        assert!(source.describe(5, "", 0).unwrap().contains("segment 3"));
        assert!(source.describe(7, "", 0).unwrap().contains("border"));
        assert!(source.describe(8, "", 0).unwrap().contains("not one of"));
        // Source for another machine gets none of it.
        let spectrum = Source::scan("        ld a,2\n        out (254),a\n        rst 10h\n        db 0", None);
        assert!(!spectrum.enterprise && spectrum.describe(1, "", 0).is_none());
    }
}

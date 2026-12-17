//! The Microsoft BASICs of two small Z80 home computers: the VZ200 and VZ300 (VTech's Laser 110 to 310) and the
//! Mattel Aquarius. Both keep a program as Microsoft's 8K BASICs do: each line a link to the next line (where it
//! is in memory), its number, the line with its keywords as single bytes from &80, numbers kept as their digits and
//! spaces as typed, and a zero; the program ends with a link of zero.
//!
//! - VZ BASIC V2.0 is TRS-80 Level II BASIC cut down, with Level II's token numbers: the words it never enabled keep
//!   their places in the table, and COPY, COLOR, VERIFY, CRUN, MODE( and SOUND take six of Level II's (TRON, TROFF,
//!   DEFSTR, LINE, EDIT and ERROR). The enabled words are those R. Quinn's "VZ Tokens and Words" (HVVZUG journal
//!   13) lists; the functions are Level II's, less its disk ones. Programs start at &7AE9, and `.vz` files hold
//!   them with a 24-byte header (as MAME's VZ snapshot loader and the VZ emulators read it).
//! - Aquarius BASIC (the S2 ROM) has Microsoft's 8K BASIC's order with PSET, PRESET, SOUND, COPY and the
//!   others in place of its ROM's extras, as the Aquarius+ project's `baq2bas.py` lists them (MIT licence). Programs
//!   start at &3903, and `.caq` tapes hold them after two synchronisation runs (twelve &FF and a zero) with a
//!   six-character name between them, as the ROM's CSAVE writes them.
//!
//! Listing and tokenising undo each other, as for the other BASICs (see `basic`): LIST's spaces are the spaces kept.

use crate::basic::Listing;

/// Which of the two BASICs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Vz,
    Aquarius,
}

/// VZ BASIC's enabled words, by their tokens, in the ROM's order (Level II's numbering).
const VZ_WORDS: [(u8, &str); 89] = [
    (0x80, "END"), (0x81, "FOR"), (0x82, "RESET"), (0x83, "SET"), (0x84, "CLS"), (0x87, "NEXT"), (0x88, "DATA"), (0x89, "INPUT"),
    (0x8A, "DIM"), (0x8B, "READ"), (0x8C, "LET"), (0x8D, "GOTO"), (0x8E, "RUN"), (0x8F, "IF"), (0x90, "RESTORE"), (0x91, "GOSUB"),
    (0x92, "RETURN"), (0x93, "REM"), (0x94, "STOP"), (0x95, "ELSE"), (0x96, "COPY"), (0x97, "COLOR"), (0x98, "VERIFY"), (0x9C, "CRUN"),
    (0x9D, "MODE("), (0x9E, "SOUND"), (0xA0, "OUT"), (0xAF, "LPRINT"), (0xB1, "POKE"), (0xB2, "PRINT"), (0xB3, "CONT"), (0xB4, "LIST"),
    (0xB5, "LLIST"), (0xB8, "CLEAR"), (0xB9, "CLOAD"), (0xBA, "CSAVE"), (0xBB, "NEW"), (0xBC, "TAB("), (0xBD, "TO"), (0xBF, "USING"),
    (0xC1, "USR"), (0xC6, "POINT"), (0xC8, "MEM"), (0xC9, "INKEY$"), (0xCA, "THEN"), (0xCB, "NOT"), (0xCC, "STEP"), (0xCD, "+"),
    (0xCE, "-"), (0xCF, "*"), (0xD0, "/"), (0xD1, "^"), (0xD2, "AND"), (0xD3, "OR"), (0xD4, ">"), (0xD5, "="),
    (0xD6, "<"), (0xD7, "SGN"), (0xD8, "INT"), (0xD9, "ABS"), (0xDA, "FRE"), (0xDB, "INP"), (0xDC, "POS"), (0xDD, "SQR"),
    (0xDE, "RND"), (0xDF, "LOG"), (0xE0, "EXP"), (0xE1, "COS"), (0xE2, "SIN"), (0xE3, "TAN"), (0xE4, "ATN"), (0xE5, "PEEK"),
    (0xEF, "CINT"), (0xF0, "CSNG"), (0xF1, "CDBL"), (0xF2, "FIX"), (0xF3, "LEN"), (0xF4, "STR$"), (0xF5, "VAL"), (0xF6, "ASC"),
    (0xF7, "CHR$"), (0xF8, "LEFT$"), (0xF9, "RIGHT$"), (0xFA, "MID$"), (0xC0, "VARPTR"), (0xC4, "STRING$"), (0xC5, "INSTR"), (0xC2, "ERL"),
    (0xC3, "ERR"),
];

/// How many of VZ_WORDS the VZ's own crunching knows: the last five are Level II words whose places the VZ kept
/// without enabling them, listed (should a program have one) but never made by typing.
const VZ_TYPED: usize = 84;

/// Aquarius BASIC's words, from &80 in order.
const AQUARIUS_WORDS: [&str; 75] = [
    "END", "FOR", "NEXT", "DATA", "INPUT", "DIM", "READ", "LET", "GOTO", "RUN", "IF", "RESTORE", "GOSUB", "RETURN", "REM", "STOP", "ON", "LPRINT",
    "COPY", "DEF", "POKE", "PRINT", "CONT", "LIST", "LLIST", "CLEAR", "CLOAD", "CSAVE", "PSET", "PRESET", "SOUND", "NEW", "TAB(", "TO", "FN", "SPC(",
    "INKEY$", "THEN", "NOT", "STEP", "+", "-", "*", "/", "^", "AND", "OR", ">", "=", "<", "SGN", "INT", "ABS", "USR", "FRE", "LPOS", "POS", "SQR",
    "RND", "LOG", "EXP", "COS", "SIN", "TAN", "ATN", "PEEK", "LEN", "STR$", "VAL", "ASC", "CHR$", "LEFT$", "RIGHT$", "MID$", "POINT",
];

impl Dialect {
    pub fn name(self) -> &'static str {
        match self {
            Dialect::Vz => "VZ200 BASIC",
            Dialect::Aquarius => "Aquarius BASIC",
        }
    }

    /// Where the program's first line is in memory.
    pub fn text_start(self) -> u16 {
        match self {
            Dialect::Vz => VZ_TEXT,
            Dialect::Aquarius => AQUARIUS_TEXT,
        }
    }

    /// The words typing makes into tokens, in the order the ROM tries them.
    fn typed(self) -> Vec<(u8, &'static str)> {
        match self {
            Dialect::Vz => VZ_WORDS[..VZ_TYPED].to_vec(),
            Dialect::Aquarius => AQUARIUS_WORDS.iter().enumerate().map(|(n, w)| (0x80 + n as u8, *w)).collect(),
        }
    }

    /// A token's word, if it has one.
    fn word(self, token: u8) -> Option<&'static str> {
        match self {
            Dialect::Vz => VZ_WORDS.iter().find(|(t, _)| *t == token).map(|(_, w)| *w),
            Dialect::Aquarius => AQUARIUS_WORDS.get(usize::from(token.wrapping_sub(0x80))).copied().filter(|_| token >= 0x80),
        }
    }

    fn token(self, word: &str) -> u8 {
        self.typed().into_iter().find(|(_, w)| *w == word).map_or(0, |(t, _)| t)
    }

}

/// Where VZ BASIC's program starts, and the system variables that say where it, its variables and its arrays are,
/// as MAME's VZ snapshot loader and the VZ300's technical reference manual give them; and where USR jumps to.
pub const VZ_TEXT: u16 = 0x7AE9;
pub const VZ_START_OF_BASIC: u16 = 0x78A4;
pub const VZ_END_OF_PROGRAM: u16 = 0x78F9;
pub const VZ_START_OF_ARRAYS: u16 = 0x78FB;
pub const VZ_END_OF_ARRAYS: u16 = 0x78FD;
pub const VZ_USR: u16 = 0x788E;

/// Where Aquarius BASIC's program starts.
pub const AQUARIUS_TEXT: u16 = 0x3903;

/// The tokens that make the rest of the line, or a DATA statement, as typed.
const fn rem_token(dialect: Dialect) -> u8 {
    match dialect {
        Dialect::Vz => 0x93,
        Dialect::Aquarius => 0x8E,
    }
}

const fn data_token(dialect: Dialect) -> u8 {
    match dialect {
        Dialect::Vz => 0x88,
        Dialect::Aquarius => 0x83,
    }
}

/// VZ BASIC's ELSE, kept with a colon before it as Level II keeps it.
const VZ_ELSE: u8 = 0x95;

/// A program's lines from the bytes as they are in memory from its start: each line's number and body, and whether
/// they run to the end link rather than breaking off where the bytes are damaged. The links are where the next line
/// is in memory, so every one must be the same distance from where the next line is in the bytes.
pub fn lines(program: &[u8]) -> (Vec<(u16, &[u8])>, bool) {
    let mut found = Vec::new();
    let mut at = 0;
    let mut base = None;
    loop {
        let Some(link) = program.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]])) else {
            return (found, false);
        };
        if link == 0 {
            return (found, true);
        }
        let Some(number) = program.get(at + 2..at + 4).map(|b| u16::from_le_bytes([b[0], b[1]])) else {
            return (found, false);
        };
        let Some(end) = program[at + 4..].iter().position(|&b| b == 0) else {
            return (found, false);
        };
        let next = at + 4 + end + 1;
        let here = link.wrapping_sub(next as u16);
        if *base.get_or_insert(here) != here {
            return (found, false);
        }
        found.push((number, &program[at + 4..at + 4 + end]));
        at = next;
    }
}

/// How long a program is in its bytes, to its end link and that link's two bytes; None if its lines don't link up.
pub fn program_length(program: &[u8]) -> Option<usize> {
    let (found, whole) = lines(program);
    whole.then(|| found.iter().map(|(_, body)| body.len() + 5).sum::<usize>() + 2)
}

/// One line as LIST shows it.
fn line_text(body: &[u8], dialect: Dialect) -> String {
    let mut text = String::new();
    let (mut quoted, mut plain, mut data) = (false, false, false);
    let mut i = 0;
    let plain_char = |byte: u8, text: &mut String| {
        if (0x20..0x7F).contains(&byte) && byte != b'{' && byte != b'}' {
            text.push(char::from(byte));
        } else {
            text.push_str(&format!("{{${byte:02x}}}"));
        }
    };
    while i < body.len() {
        let byte = body[i];
        i += 1;
        if byte == b'"' {
            quoted = !quoted;
        }
        if quoted || plain || (data && byte != b':') || byte < 0x80 {
            // The colon kept before the VZ's ELSE isn't listed.
            if !quoted && !plain && !data && dialect == Dialect::Vz && byte == b':' && body.get(i) == Some(&VZ_ELSE) {
                continue;
            }
            if byte == b':' {
                data = false;
            }
            plain_char(byte, &mut text);
            continue;
        }
        match dialect.word(byte) {
            Some(word) => {
                text.push_str(word);
                plain = byte == rem_token(dialect);
                data = byte == data_token(dialect);
            }
            None => text.push_str(&format!("{{${byte:02x}}}")),
        }
    }
    text
}

/// Lists a program from its bytes as they are in memory from its start.
pub fn list(program: &[u8], dialect: Dialect) -> Listing {
    let mut listing = Listing { dialect: dialect.name(), ..Listing::default() };
    let (found, whole) = lines(program);
    if found.is_empty() {
        listing.notes.push(crate::i18n::tr("The program's lines don't link up as a Microsoft BASIC program's do, so it can't be listed.").into());
        return listing;
    }
    for (number, body) in &found {
        listing.lines.push(format!("{number} {}", line_text(body, dialect)));
    }
    if !whole {
        let last = found.last().map_or(0, |(number, _)| *number);
        listing.notes.push(crate::i18n::tf!("The program is damaged after line {last}: the next line's link doesn't lead to a line, so the listing stops there."));
    } else if let Some(length) = program_length(program)
        && program.len() > length + 32
    {
        listing.notes.push(crate::i18n::tf!("{} bytes follow the program: machine code, or its variables.", program.len() - length));
    }
    listing
}

/// Tokenises a listing into a program as it goes in memory from the dialect's start, its end link included. Words
/// are found as the ROM finds them, the first in its table that the text starts with (so TO is found inside
/// TOTAL, as on the machine); letters outside strings are made capitals, as the keyboard types them; spaces are
/// kept; `?` is PRINT; after REM the rest of the line, and after DATA the rest of the statement, are as typed.
pub fn tokenise<S: AsRef<str>>(source: &[S], dialect: Dialect) -> Result<Vec<u8>, String> {
    let words = dialect.typed();
    let mut out = Vec::new();
    let mut previous: Option<u32> = None;
    let mut address = dialect.text_start();
    for (index, line) in source.iter().enumerate() {
        let trimmed = line.as_ref().trim();
        if trimmed.is_empty() {
            continue;
        }
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        let number: u32 = trimmed[..digits].parse().ok().filter(|n| *n <= 65529).ok_or_else(|| crate::i18n::tf!("Line {} doesn't start with a line number from 0 to 65529.", index + 1))?;
        if previous.is_some_and(|p| number <= p) {
            return Err(crate::i18n::tf!("Line {}: line numbers have to go up, and {number} comes after {}.", index + 1, previous.unwrap_or(0)));
        }
        previous = Some(number);
        let rest = trimmed[digits..].trim_start();
        if let Some(c) = rest.chars().find(|c| !c.is_ascii() || c.is_ascii_control()) {
            return Err(crate::i18n::tf!("Line {} has a character {} hasn't: {c:?}.", index + 1, dialect.name()));
        }
        let text: Vec<char> = rest.chars().collect();
        let mut body: Vec<u8> = Vec::new();
        let (mut quoted, mut rem, mut data) = (false, false, false);
        let mut at = 0;
        while at < text.len() {
            let c = text[at];
            if rem || quoted || (data && c != ':') {
                if c == '"' && !rem {
                    quoted = !quoted;
                }
                body.push(if dialect == Dialect::Vz { c.to_ascii_uppercase() as u8 } else { c as u8 });
                at += 1;
                continue;
            }
            data = false;
            match c {
                '"' => {
                    quoted = true;
                    body.push(b'"');
                    at += 1;
                    continue;
                }
                '?' => {
                    body.push(dialect.token("PRINT"));
                    at += 1;
                    continue;
                }
                _ => {}
            }
            let upper: String = text[at..].iter().map(|c| c.to_ascii_uppercase()).collect();
            if let Some((token, word)) = words.iter().find(|(_, w)| upper.starts_with(w)) {
                if dialect == Dialect::Vz && *token == VZ_ELSE && body.iter().rev().find(|b| **b != b' ') != Some(&b':') {
                    body.push(b':');
                }
                body.push(*token);
                rem = *token == rem_token(dialect);
                data = *token == data_token(dialect);
                at += word.chars().count();
                continue;
            }
            body.push(c.to_ascii_uppercase() as u8);
            at += 1;
        }
        if body.len() > 250 {
            return Err(crate::i18n::tf!("Line {} is too long for {}: it's {} bytes once tokenised, and a line can have 250.", index + 1, dialect.name(), body.len()));
        }
        let length = body.len() as u16 + 5;
        address = address.wrapping_add(length);
        out.extend(address.to_le_bytes());
        out.extend((number as u16).to_le_bytes());
        out.extend(body);
        out.push(0);
    }
    out.extend([0, 0]);
    Ok(out)
}

/// A program's lines linked again for where it's put in memory (each link where the next line will be), as BASIC
/// does after loading one.
pub fn relink(program: &[u8], start: u16) -> Vec<u8> {
    let (found, _) = lines(program);
    let mut out = Vec::new();
    let mut address = start;
    for (number, body) in found {
        address = address.wrapping_add(body.len() as u16 + 5);
        out.extend(address.to_le_bytes());
        out.extend(number.to_le_bytes());
        out.extend(body);
        out.push(0);
    }
    out.extend([0, 0]);
    out
}

// ---------- VZ files ----------

/// A `.vz` file's kinds: a BASIC program, or machine code.
pub const VZ_BASIC: u8 = 0xF0;
pub const VZ_CODE: u8 = 0xF1;

/// A `.vz` file: "VZF0", the name in sixteen bytes and a zero, its kind, and where it goes; then its bytes.
pub fn vz_file(name: &str, kind: u8, start: u16, bytes: &[u8]) -> Vec<u8> {
    let mut out = b"VZF0".to_vec();
    let mut named: Vec<u8> = name.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').map(|c| c.to_ascii_uppercase() as u8).take(16).collect();
    named.resize(17, 0);
    out.extend(named);
    out.push(kind);
    out.extend(start.to_le_bytes());
    out.extend(bytes);
    out
}

/// What's in a `.vz` file: its name, its kind, where it goes and its bytes. Both of the magic words VZ emulators
/// write ("VZF0" and "VZFO", and the two spaces and two zeros of the oldest) are taken.
pub fn read_vz(bytes: &[u8]) -> Result<(String, u8, u16, &[u8]), String> {
    let magic = bytes.get(..4).unwrap_or_default();
    if bytes.len() < 24 || !(magic == b"VZF0" || magic == b"VZFO" || magic == b"  \0\0") || !matches!(bytes[21], VZ_BASIC | VZ_CODE) {
        return Err(crate::i18n::tr("This isn't a VZ200 file: it doesn't start with VZF0 and a BASIC or machine code type.").into());
    }
    let name = bytes[4..21].iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect::<String>().trim_end().to_string();
    Ok((name, bytes[21], u16::from_le_bytes([bytes[22], bytes[23]]), &bytes[24..]))
}

/// Whether bytes are a `.vz` file.
pub fn is_vz(bytes: &[u8]) -> bool {
    read_vz(bytes).is_ok()
}

/// Lists a `.vz` file's BASIC program, or says what's in it.
pub fn list_vz(bytes: &[u8]) -> Listing {
    match read_vz(bytes) {
        Ok((name, VZ_BASIC, start, program)) => {
            let mut listing = list(program, Dialect::Vz);
            listing.info.push((crate::i18n::tr("Name").into(), name));
            if start != VZ_TEXT {
                listing.info.push((crate::i18n::tr("Loads at").into(), format!("&{start:04X}")));
            }
            listing
        }
        Ok((name, _, start, code)) => Listing {
            dialect: Dialect::Vz.name(),
            info: vec![(crate::i18n::tr("Name").into(), name)],
            notes: vec![crate::i18n::tf!("This is machine code, not BASIC: {} bytes, loaded and started at &{start:04X}.", code.len())],
            ..Listing::default()
        },
        Err(problem) => Listing { dialect: Dialect::Vz.name(), notes: vec![problem], ..Listing::default() },
    }
}

// ---------- Aquarius tapes ----------

/// A synchronisation run on an Aquarius tape: twelve &FF and a zero.
fn caq_sync(out: &mut Vec<u8>) {
    out.extend([0xFF; 12]);
    out.push(0);
}

/// A `.caq` tape of a BASIC program, as CSAVE writes it: a sync, the name in six characters, another sync, the
/// program (its lines and end link) and the zeros CSAVE ends with.
pub fn caq_file(name: &str, program: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    caq_sync(&mut out);
    let mut named: Vec<u8> = name.chars().filter(|c| c.is_ascii_graphic()).map(|c| c.to_ascii_uppercase() as u8).take(6).collect();
    named.resize(6, b' ');
    out.extend(named);
    caq_sync(&mut out);
    out.extend(program);
    out.extend([0; 15]);
    out
}

/// What's on a `.caq` tape: its name and what follows the second sync; None if it isn't one.
pub fn read_caq(bytes: &[u8]) -> Option<(String, &[u8])> {
    let sync = |at: usize| bytes.get(at..at + 13).is_some_and(|b| b[..12].iter().all(|x| *x == 0xFF) && b[12] == 0);
    if !sync(0) || !sync(19) {
        return None;
    }
    let name = bytes[13..19].iter().map(|b| if b.is_ascii_graphic() || *b == b' ' { char::from(*b) } else { '?' }).collect::<String>().trim_end().to_string();
    Some((name, &bytes[32..]))
}

pub fn is_caq(bytes: &[u8]) -> bool {
    read_caq(bytes).is_some()
}

/// Lists a `.caq` tape's BASIC program, or says what's on it. A tape of a numeric array (machine code is often
/// kept in one, loaded with CLOAD*) is named `######` by CSAVE*.
pub fn list_caq(bytes: &[u8]) -> Listing {
    let Some((name, data)) = read_caq(bytes) else {
        return Listing { dialect: Dialect::Aquarius.name(), notes: vec![crate::i18n::tr("This isn't an Aquarius tape: it doesn't start with the twelve &FF bytes and a zero CSAVE writes.").into()], ..Listing::default() };
    };
    if name.starts_with("######") {
        return Listing { dialect: Dialect::Aquarius.name(), notes: vec![crate::i18n::tf!("This tape holds a numeric array ({} bytes), as CSAVE* writes one; such arrays often hold machine code, loaded with CLOAD*.", data.len())], ..Listing::default() };
    }
    let mut listing = list(data, Dialect::Aquarius);
    listing.info.push((crate::i18n::tr("Name on the tape").into(), name));
    listing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vz_listing_tokenises_and_lists_back() {
        let source = ["10 CLS:COLOR 2,1", "20 FOR I=1 TO 10:PRINT \"Hi \";I:NEXT", "30 IF A>1 THEN 10 ELSE 40", "40 REM print stays", "50 DATA PRINT,1:SOUND 20,3", "60 ?MODE(1)"];
        let program = tokenise(&source, Dialect::Vz).unwrap();
        // 10 CLS:COLOR 2,1 — its link is to the next line, 7AE9 plus its own length.
        assert_eq!(&program[2..9], &[10, 0, 0x84, b':', 0x97, b' ', b'2']);
        assert_eq!(u16::from_le_bytes([program[0], program[1]]), VZ_TEXT + 5 + 7, "CLS, a colon, COLOR and \" 2,1\"");
        let listing = list(&program, Dialect::Vz);
        assert_eq!(listing.lines[0], "10 CLS:COLOR 2,1");
        assert_eq!(listing.lines[1], "20 FOR I=1 TO 10:PRINT \"HI \";I:NEXT", "the VZ has capitals only");
        assert_eq!(listing.lines[2], "30 IF A>1 THEN 10 ELSE 40", "the colon before ELSE isn't listed");
        assert!(program.windows(2).any(|w| w == [b':', VZ_ELSE]), "but it's kept");
        assert_eq!(listing.lines[3], "40 REM PRINT STAYS");
        assert_eq!(listing.lines[4], "50 DATA PRINT,1:SOUND 20,3");
        assert_eq!(listing.lines[5], "60 PRINTMODE(1)");
        assert_eq!(program_length(&program), Some(program.len()));
        assert_eq!(&program[program.len() - 2..], &[0, 0]);
        // Listed lines tokenise back to the same bytes.
        assert_eq!(tokenise(&listing.lines, Dialect::Vz).unwrap(), program);
        // Words the VZ never enabled stay letters.
        let on = tokenise(&["10 ON X GOTO 20"], Dialect::Vz).unwrap();
        assert_eq!(&on[4..7], b"ON ");
    }

    #[test]
    fn an_aquarius_listing_tokenises_as_its_rom_does() {
        let program = tokenise(&["10 PSET(10,20):SOUND(100,200)", "20 a$=inkey$:if a$=\"\" then 20"], Dialect::Aquarius).unwrap();
        assert_eq!(&program[4..6], &[0x9C, b'(']);
        assert_eq!(u16::from_le_bytes([program[0], program[1]]), AQUARIUS_TEXT + 5 + 19);
        let listing = list(&program, Dialect::Aquarius);
        assert_eq!(listing.dialect, "Aquarius BASIC");
        assert_eq!(listing.lines, ["10 PSET(10,20):SOUND(100,200)", "20 A$=INKEY$:IF A$=\"\" THEN 20"]);
        assert_eq!(tokenise(&listing.lines, Dialect::Aquarius).unwrap(), program);
        let moved = relink(&program, 0x4000);
        assert_eq!(u16::from_le_bytes([moved[0], moved[1]]), 0x4000 + 5 + 19);
        assert_eq!(relink(&moved, AQUARIUS_TEXT), program);
        assert!(tokenise(&["20 A=1", "10 B=2"], Dialect::Aquarius).unwrap_err().contains("go up"));
        assert!(tokenise(&["PRINT"], Dialect::Aquarius).unwrap_err().contains("line number"));
        assert!(tokenise(&["10 PRINT \"\u{e9}\""], Dialect::Aquarius).unwrap_err().contains('\u{e9}'));
    }

    #[test]
    fn vz_files_and_aquarius_tapes_hold_their_programs() {
        let program = tokenise(&["10 PRINT 1"], Dialect::Vz).unwrap();
        let file = vz_file("demo", VZ_BASIC, VZ_TEXT, &program);
        assert_eq!(file.len(), 24 + program.len());
        assert!(is_vz(&file));
        let (name, kind, start, bytes) = read_vz(&file).unwrap();
        assert_eq!((name.as_str(), kind, start, bytes), ("DEMO", VZ_BASIC, VZ_TEXT, &program[..]));
        assert_eq!(list_vz(&file).lines, ["10 PRINT 1"]);
        let code = vz_file("m", VZ_CODE, 0x8000, &[0xC9]);
        assert!(list_vz(&code).notes[0].contains("&8000"));
        assert!(!is_vz(b"VZF0 too short"));
        let aquarius = tokenise(&["10 PRINT 1"], Dialect::Aquarius).unwrap();
        let tape = caq_file("hello", &aquarius);
        assert!(is_caq(&tape));
        assert_eq!(read_caq(&tape).map(|(n, _)| n), Some("HELLO".to_string()));
        let listing = list_caq(&tape);
        assert_eq!(listing.lines, ["10 PRINT 1"]);
        assert!(!is_caq(&[0xFF; 40]));
    }

    #[test]
    fn other_machines_programs_are_not_taken_for_these() {
        // A Spectrum tape, a TRS-80 tape and an MSX one aren't VZ files or Aquarius tapes.
        let spectrum = crate::basic::spectrum_tape(&crate::basic::tokenise_spectrum(&["10 PRINT 1"], crate::basic::ZxDialect::Spectrum).unwrap(), "s", None);
        let trs80 = [&[0u8; 32][..], &[0xA5, 0x55], b"BASIC"].concat();
        let msx = [0x1F, 0xA6, 0xDE, 0xBA, 0xCC, 0x13, 0x7D, 0x74, 0xD3, 0xD3, 0xD3].to_vec();
        for bytes in [spectrum, trs80, msx] {
            assert!(!is_vz(&bytes) && !is_caq(&bytes));
        }
    }
}

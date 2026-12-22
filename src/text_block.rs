//! A stretch of text inside a binary file (a demo's scroll text, a game's messages) edited as if it were a text
//! file of its own, without the file's other bytes ever being at risk. This is the logic: finding the stretch,
//! guessing how its letters are stored, learning the rules it keeps to (its length, its line breaks, its case),
//! and turning the text typed back into exactly the bytes that go in. The tab and its bar are `text_block_host`.

use crate::charset::{self, Charset, Family, Kind};

/// How a stretch of text ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// Nothing marks the end: the block's length is all there is.
    None,
    /// A byte after the block (a zero or $FF), which is never touched.
    Byte(u8),
    /// The last character has its top bit set, as some demos mark the end of a string.
    HighBit,
}

impl End {
    /// What the menu and the box say was found.
    pub fn describe(self) -> String {
        match self {
            End::None => crate::i18n::tr("no end marker, so the length is as chosen").to_string(),
            End::Byte(0) => crate::i18n::tr("ended by a zero byte").to_string(),
            End::Byte(b) => crate::i18n::tf!("ended by the byte ${b:02X}"),
            End::HighBit => crate::i18n::tr("ended by a last character with its top bit set").to_string(),
        }
    }
}

/// What a block is filled out with when the text is shorter than the room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pad {
    Spaces,
    Zeros,
}

/// Which characters the text is stored as.
#[derive(Clone, Copy)]
pub enum Coding {
    /// A character set's own table, as the hex view shows it.
    Set { charset: &'static Charset, state: usize },
    /// A demo's own font order: the byte plus this is the ASCII code (A = 0 is 65, A = 1 is 64, space = 0 is 32).
    /// ... and, for a font whose space isn't where ASCII has it, the byte that is the space.
    Offset(i32, Option<u8>),
}

impl PartialEq for Coding {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Coding::Set { charset: a, state: x }, Coding::Set { charset: b, state: y }) => a.id == b.id && x == y,
            (Coding::Offset(a, x), Coding::Offset(b, y)) => a == b && x == y,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Coding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

impl Coding {
    /// The character set the hex view reads a file in, or Latin-1 where that isn't a set of single bytes.
    pub fn of_file(charset: &'static Charset, state: usize) -> Coding {
        if matches!(charset.family, Family::Bytes) { Coding::Set { charset, state } } else { Coding::Set { charset: charset::known("iso-8859-1"), state: 0 } }
    }

    pub fn name(&self) -> String {
        match self {
            Coding::Set { charset, .. } => charset.name.clone(),
            Coding::Offset(delta, space) => {
                // Which byte is the letter A: that says the font's order.
                let order = match 65 - *delta {
                    k @ 0..=9 => crate::i18n::tf!("Own font order, A = {k}"),
                    _ if *delta == 32 => crate::i18n::tr("Own font order, space = 0 (ASCII minus 32)").to_string(),
                    _ if *delta == 0 => crate::i18n::tr("Plain ASCII").to_string(),
                    _ => crate::i18n::tf!("Own font order, ASCII {delta:+}"),
                };
                match space {
                    Some(byte) => crate::i18n::tf!("{order}, space = {byte}"),
                    None => order,
                }
            }
        }
    }

    /// The character a byte stands for, where it stands for one that can be typed and written back as the same byte.
    pub fn char_of(&self, byte: u8) -> Option<char> {
        match self {
            Coding::Set { charset, state } => {
                let entry = charset.entry(*state, byte)?;
                let c = entry.unicode?;
                if entry.kind != Kind::Printable || c.is_control() || c == '\u{FFFD}' {
                    return None;
                }
                (charset.table(*state)?.byte_of(c) == Some(byte)).then_some(c)
            }
            Coding::Offset(delta, space) => {
                if *space == Some(byte) {
                    return Some(' ');
                }
                let code = i32::from(byte) + delta;
                // With the space somewhere else, the byte ASCII would make one is nothing.
                (0x20..=0x7E).contains(&code).then(|| char::from_u32(code as u32)).flatten().filter(|c| space.is_none() || *c != ' ')
            }
        }
    }

    pub fn byte_of(&self, c: char) -> Option<u8> {
        match self {
            Coding::Set { charset, state } => {
                let byte = charset.table(*state)?.byte_of(c)?;
                (self.char_of(byte) == Some(c)).then_some(byte)
            }
            Coding::Offset(delta, space) => {
                if c == ' ' && space.is_some() {
                    return *space;
                }
                let code = c as u32;
                if !(0x20..=0x7E).contains(&code) {
                    return None;
                }
                u8::try_from(code as i32 - delta).ok().filter(|b| self.char_of(*b) == Some(c))
            }
        }
    }

    /// The bytes the set uses for line breaks, longest first.
    fn break_candidates(&self) -> Vec<Vec<u8>> {
        match self {
            Coding::Offset(..) => Vec::new(),
            Coding::Set { charset, .. } => {
                let (cr, lf) = if charset.ebcdic { (0x0D, 0x25) } else { charset.cr_lf.unwrap_or((0x0D, 0x0A)) };
                let mut found = vec![vec![cr, lf], vec![lf], vec![cr]];
                if charset.ebcdic {
                    found.insert(2, vec![0x15]);
                }
                if charset.id.contains("atascii") {
                    found.push(vec![0x9B]);
                }
                found.retain(|seq| seq.iter().all(|b| self.char_of(*b).is_none()));
                found
            }
        }
    }
}

/// How readable some bytes would be under a way of reading them: higher is more like English.
fn readability(bytes: &[u8], char_of: impl Fn(u8) -> Option<char>) -> f32 {
    const FREQUENCY: [f32; 26] = [8.2, 1.5, 2.8, 4.3, 12.7, 2.2, 2.0, 6.1, 7.0, 0.2, 0.8, 4.0, 2.4, 6.7, 7.5, 1.9, 0.1, 6.0, 6.3, 9.1, 2.8, 1.0, 2.4, 0.2, 2.0, 0.1];
    if bytes.is_empty() {
        return 0.0;
    }
    let mut total = 0.0;
    for &byte in bytes {
        total += match char_of(byte) {
            Some(' ') => 12.0,
            Some(c) if c.is_ascii_alphabetic() => FREQUENCY[usize::from(c.to_ascii_lowercase() as u8 - b'a')],
            Some(c) if c.is_ascii_digit() => 1.0,
            Some('.' | ',' | '!' | '?' | '\'' | '-' | ':' | ';' | '"' | '(' | ')') => 1.5,
            Some(_) => -3.0,
            None => -8.0,
        };
    }
    total / bytes.len() as f32
}

/// Own-font-order guesses for some text, best first, each with how readable it makes the text. Only offsets that
/// make most of the bytes into characters are kept.
pub fn guess_offsets(bytes: &[u8]) -> Vec<(Coding, f32)> {
    let mut found: Vec<(Coding, f32)> = Vec::new();
    for delta in -160..=100 {
        let plain = Coding::Offset(delta, None);
        // A font puts its space where it likes: the commonest byte that isn't a letter or digit under this offset, if it
        // is common enough to be one, is tried as the space too.
        let mut counts = [0usize; 256];
        for &b in bytes {
            if !plain.char_of(b).is_some_and(|c| c.is_ascii_alphanumeric()) {
                counts[usize::from(b)] += 1;
            }
        }
        let (common, times) = counts.iter().enumerate().max_by_key(|(_, n)| **n).map_or((0, 0), |(b, n)| (b as u8, *n));
        let mut options = vec![plain];
        if times >= 2 && times * 20 >= bytes.len() && plain.char_of(common) != Some(' ') {
            options.push(Coding::Offset(delta, Some(common)));
        }
        let best = options
            .into_iter()
            .filter(|coding| bytes.iter().filter(|b| coding.char_of(**b).is_some()).count() * 10 >= bytes.len() * 9)
            .map(|coding| (coding, readability(bytes, |b| coding.char_of(b))))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        found.extend(best);
    }
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found.truncate(4);
    found
}

/// How much better an own font order has to read than the file's character set to be offered first.
const MUCH_BETTER: f32 = 1.5;

/// The ways to read some bytes worth offering, the best first: an own font order that is much better than the
/// file's character set comes before it.
pub fn suggestions(bytes: &[u8], file: Coding) -> Vec<Coding> {
    // What fills a block out isn't text to be judged.
    let end = bytes.iter().rposition(|b| *b != 0 && *b != 0xFF).map_or(0, |i| i + 1);
    let bytes = &bytes[..end];
    let plain = readability(bytes, |b| file.char_of(b));
    let mut offsets = guess_offsets(bytes);
    // The same as the file's own set when that reads ASCII's way: nothing new.
    offsets.retain(|(coding, _)| !matches!(coding, Coding::Offset(0, None)) || file.char_of(b'A') != Some('A'));
    let mut out = Vec::new();
    if let Some((best, score)) = offsets.first().copied()
        && score > plain + MUCH_BETTER
        && best != file
    {
        out.push(best);
    }
    out.push(file);
    for (coding, _) in offsets.into_iter().take(3) {
        if !out.contains(&coding) {
            out.push(coding);
        }
    }
    out
}

/// A stretch of a file found as text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Found {
    pub start: usize,
    pub len: usize,
    pub end: End,
}

/// Whether a byte is a zero or $FF that ends text: $FF always is, even where a set has a letter there.
fn is_marker(byte: u8, coding: &Coding) -> bool {
    byte == 0xFF || (byte == 0 && coding.char_of(0).is_none())
}

/// What a byte may be inside text that is being found: a character, or a line break.
fn is_text_byte(coding: &Coding, byte: u8) -> bool {
    !is_marker(byte, coding) && coding.char_of(byte).is_some() || (!matches!(coding, Coding::Offset(..)) && coding.break_candidates().iter().any(|seq| seq.len() == 1 && seq[0] == byte))
}

/// The text block round `at`, grown both ways over bytes that read as text in the coding, up to an end marker: a zero
/// or $FF byte, or a last character with its top bit set. Needs at least a few characters.
pub fn find_block(bytes: &[u8], at: usize, coding: &Coding) -> Option<Found> {
    if bytes.is_empty() {
        return None;
    }
    let at = at.min(bytes.len() - 1);
    // On a marker or a stray byte just after the text, the text is before it.
    let mut anchor = at;
    if !is_text_byte(coding, bytes[anchor]) {
        if anchor > 0 && (is_text_byte(coding, bytes[anchor - 1]) || is_high_end(bytes, anchor, coding)) {
            anchor -= 1;
        } else {
            return None;
        }
    }
    let mut start = anchor;
    while start > 0 && is_text_byte(coding, bytes[start - 1]) {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < bytes.len() && is_text_byte(coding, bytes[end]) {
        end += 1;
    }
    let mut marker = End::None;
    if end < bytes.len() {
        let next = bytes[end];
        if is_marker(next, coding) {
            marker = End::Byte(next);
        } else if is_high_end(bytes, end, coding) && end > start {
            marker = End::HighBit;
            end += 1;
        }
    }
    // Where the set reads high bytes as letters, a last one with its top bit set, after plain ones, is the end.
    if marker == End::None && end - start >= 3 && last_is_high(&bytes[start..end], coding) {
        marker = End::HighBit;
    }
    (end - start >= 3).then_some(Found { start, len: end - start, end: marker })
}

/// Whether the byte at `at` is a character with its top bit set, which the coding doesn't read as one with it set.
fn is_high_end(bytes: &[u8], at: usize, coding: &Coding) -> bool {
    let byte = bytes[at];
    byte >= 0x80 && coding.char_of(byte).is_none() && coding.char_of(byte & 0x7F).is_some() && coding.char_of(byte & 0x7F) != Some(' ')
}

/// Whether some text has only its last character with the top bit set, as a string marked by it ends.
fn last_is_high(region: &[u8], coding: &Coding) -> bool {
    match region.split_last() {
        Some((&last, rest)) => last >= 0x80 && !rest.is_empty() && rest.iter().all(|b| *b < 0x80) && coding.char_of(last & 0x7F).is_some(),
        None => false,
    }
}

/// How a chosen stretch ends, by its bytes: a zero or $FF byte last in it or just after it, or a last character with
/// its top bit set. The stretch is first made without the marker if it includes one.
pub fn shape(bytes: &[u8], start: usize, len: usize, coding: &Coding) -> Option<Found> {
    if start > bytes.len() || len > bytes.len() - start {
        return None;
    }
    let region = &bytes[start..start + len];
    if let Some(&last) = region.last()
        && is_marker(last, coding)
    {
        return Some(Found { start, len: len - 1, end: End::Byte(last) });
    }
    if let Some(&next) = bytes.get(start + len)
        && is_marker(next, coding)
    {
        return Some(Found { start, len, end: End::Byte(next) });
    }
    if len > 1 && (is_high_end(bytes, start + len - 1, coding) || last_is_high(region, coding)) {
        return Some(Found { start, len, end: End::HighBit });
    }
    Some(Found { start, len, end: End::None })
}

/// Whether a text's letters are all of one case, so that typing the other is made into it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Case {
    Any,
    Upper,
    Lower,
}

/// What a block keeps to, learned from what is in it.
#[derive(Clone, Debug)]
pub struct Rules {
    pub coding: Coding,
    /// The bytes a line break is, when the block has any; none means the breaks typed are for reading only.
    pub breaks: Option<Vec<u8>>,
    pub case: Case,
    /// For an own font order, the bytes the font has: nothing outside them can be written.
    pub span: Option<(u8, u8)>,
}

/// One piece of a text: a character, a line break or a token for a byte of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Piece {
    Char(char),
    Break,
    Token(u8),
}

fn hex_digit(c: char) -> Option<u8> {
    c.to_digit(16).map(|d| d as u8)
}

/// The token `{$1F}` at the start of these characters, if there is one.
fn token_at(chars: &[char], at: usize) -> Option<u8> {
    let part = chars.get(at..at + 5)?;
    if part[0] == '{' && part[1] == '$' && part[4] == '}' {
        Some(hex_digit(part[2])? * 16 + hex_digit(part[3])?)
    } else {
        None
    }
}

fn token_text(byte: u8) -> String {
    format!("{{${byte:02X}}}")
}

impl Rules {
    /// Reads off the rules a block keeps to from its bytes, with the end marker (if inside) not among them.
    pub fn learn(coding: Coding, region: &[u8]) -> Rules {
        let mut counts: Vec<(Vec<u8>, usize)> = Vec::new();
        for seq in coding.break_candidates() {
            let mut count = 0;
            let mut i = 0;
            while i < region.len() {
                if region[i..].starts_with(&seq) {
                    count += 1;
                    i += seq.len();
                } else {
                    i += 1;
                }
            }
            counts.push((seq, count));
        }
        // A pair counted as one break isn't also counted as two single ones.
        let pair = counts.first().filter(|(seq, count)| seq.len() == 2 && *count > 0).map(|(seq, count)| (seq.clone(), *count));
        let breaks = if let Some((seq, _)) = pair {
            Some(seq)
        } else {
            counts.iter().filter(|(_, count)| *count > 0).max_by_key(|(_, count)| *count).map(|(seq, _)| seq.clone())
        };
        let (mut upper, mut lower) = (false, false);
        let (mut low, mut high) = (u8::MAX, 0u8);
        for &byte in region {
            if let Some(c) = coding.char_of(byte) {
                upper |= c.is_uppercase();
                lower |= c.is_lowercase();
                low = low.min(byte);
                high = high.max(byte);
            }
        }
        let case = match (upper, lower) {
            (true, false) => Case::Upper,
            (false, true) => Case::Lower,
            _ => Case::Any,
        };
        // An own font starts at its first glyph and has the letters up to Z: what it has is everything up to the last
        // byte the block uses (or its Z, if that's more).
        let span = (matches!(coding, Coding::Offset(..)) && low <= high).then(|| {
            let z = coding.byte_of('Z').filter(|_| (low..=high).any(|b| coding.char_of(b).is_some_and(|c| c.is_ascii_alphabetic()))).unwrap_or(0);
            (0, high.max(z))
        });
        Rules { coding, breaks, case, span }
    }

    /// Whether the text shows as one long line, since there are no line breaks to lay it out by.
    pub fn wraps(&self) -> bool {
        self.breaks.is_none()
    }

    fn pieces(&self, text: &str) -> Vec<Piece> {
        let chars: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            if let Some(byte) = token_at(&chars, i) {
                out.push(Piece::Token(byte));
                i += 5;
            } else {
                out.push(if chars[i] == '\n' { Piece::Break } else { Piece::Char(chars[i]) });
                i += 1;
            }
        }
        out
    }

    /// The text for some bytes: characters as they are, line breaks as new lines, and anything else as a token.
    pub fn decode(&self, bytes: &[u8]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < bytes.len() {
            if let Some(seq) = &self.breaks
                && bytes[i..].starts_with(seq)
            {
                out.push('\n');
                i += seq.len();
                continue;
            }
            match self.coding.char_of(bytes[i]) {
                // A real "{$" would read as a token that wasn't, so its first character is one.
                Some('{') if bytes.get(i + 1).and_then(|b| self.coding.char_of(*b)) == Some('$') => out.push_str(&token_text(bytes[i])),
                Some(c) => out.push(c),
                None => out.push_str(&token_text(bytes[i])),
            }
            i += 1;
        }
        out
    }

    /// The bytes a text is, without any filling out, and the characters that couldn't be written (taken out).
    pub fn encode(&self, text: &str) -> (Vec<u8>, Vec<char>) {
        let mut bytes = Vec::new();
        let mut refused = Vec::new();
        for piece in self.pieces(text) {
            match piece {
                Piece::Token(byte) => bytes.push(byte),
                Piece::Break => {
                    if let Some(seq) = &self.breaks {
                        bytes.extend_from_slice(seq);
                    }
                }
                Piece::Char(c) => match self.writable(c).and_then(|c| self.coding.byte_of(c)) {
                    Some(byte) => bytes.push(byte),
                    None => refused.push(c),
                },
            }
        }
        (bytes, refused)
    }

    /// The character a typed one is written as: itself, or its other case where the block keeps to one; None if it
    /// can't be written.
    pub fn writable(&self, c: char) -> Option<char> {
        let c = match self.case {
            Case::Upper if c.is_lowercase() => c.to_uppercase().next().filter(|u| u.is_uppercase())?,
            Case::Lower if c.is_uppercase() => c.to_lowercase().next().filter(|u| u.is_lowercase())?,
            _ => c,
        };
        let byte = self.coding.byte_of(c)?;
        match self.span {
            Some((low, high)) if byte < low || byte > high => None,
            _ => Some(c),
        }
    }

    /// How many bytes a text will take: line breaks only where they're written.
    pub fn used(&self, text: &str) -> usize {
        self.encode(text).0.len()
    }

    /// A text made fit to be written: characters in the case the block keeps to, what can't be written taken out,
    /// carriage returns gone. Also where a place in the text (a count of characters) has moved to, and what was refused.
    pub fn tidy(&self, text: &str, caret: usize) -> (String, usize, Vec<char>) {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut refused = Vec::new();
        let mut new_caret = 0;
        let mut kept = 0;
        let mut i = 0;
        while i < chars.len() {
            if i == caret {
                new_caret = kept;
            }
            if token_at(&chars, i).is_some() {
                out.extend(&chars[i..i + 5]);
                kept += 5;
                if caret > i && caret < i + 5 {
                    new_caret = kept;
                }
                i += 5;
                continue;
            }
            let c = chars[i];
            if c == '\n' {
                out.push('\n');
                kept += 1;
            } else if c != '\r' {
                match self.writable(c) {
                    Some(w) => {
                        out.push(w);
                        kept += 1;
                    }
                    None => refused.push(c),
                }
            }
            i += 1;
        }
        if caret >= chars.len() {
            new_caret = kept;
        }
        (out, new_caret, refused)
    }
}

/// A block in a file, opened for editing.
#[derive(Clone, Debug)]
pub struct Block {
    pub start: usize,
    /// How many bytes the text may take, which never changes.
    pub len: usize,
    pub end: End,
    pub pad: Pad,
    pub rules: Rules,
    /// The bytes the block and its end marker were when last read or written, to tell the file changed under it.
    pub known: Vec<u8>,
}

/// Why a text can't be written.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    TooLong(usize),
}

impl Block {
    /// Opens the block `found` in a file, read in `coding`: its text, and what it keeps to.
    pub fn open(file: &[u8], found: Found, coding: Coding) -> Option<(Block, String)> {
        let Found { start, len, end } = found;
        if start > file.len() || len > file.len() - start || (len == 0 && end == End::None) {
            return None;
        }
        let mut region = file[start..start + len].to_vec();
        if end == End::HighBit
            && let Some(last) = region.last_mut()
        {
            *last &= 0x7F;
        }
        let rules = Rules::learn(coding, &region);
        let space = coding.byte_of(' ');
        // Zeros only fill a block out where a zero byte isn't a letter of the font.
        let zeros = if coding.char_of(0).is_none() { region.iter().rev().take_while(|b| **b == 0).count() } else { 0 };
        let spaces = space.map_or(0, |s| region.iter().rev().take_while(|b| **b == s).count());
        let (pad, kept) = if zeros > 0 && end != End::HighBit {
            (Pad::Zeros, region.len() - zeros)
        } else if spaces >= 2 || (end == End::HighBit && spaces >= 1) {
            (Pad::Spaces, region.len() - spaces)
        } else {
            (Pad::Spaces, region.len())
        };
        let text = rules.decode(&region[..kept]);
        let known = Self::known_of(file, found);
        Some((Block { start, len, end, pad, rules, known }, text))
    }

    fn known_of(file: &[u8], found: Found) -> Vec<u8> {
        let to = (found.start + found.len + usize::from(matches!(found.end, End::Byte(_)))).min(file.len());
        file[found.start..to].to_vec()
    }

    pub fn found(&self) -> Found {
        Found { start: self.start, len: self.len, end: self.end }
    }

    /// Whether the file still has this block's bytes (and end marker) as they were last read or written.
    #[cfg(test)]
    pub fn unchanged_in(&self, file: &[u8]) -> bool {
        let to = self.start + self.known.len();
        to <= file.len() && file[self.start..to] == self.known[..]
    }

    /// How many more bytes the text may take.
    pub fn room(&self, text: &str) -> usize {
        self.len.saturating_sub(self.rules.used(text))
    }

    /// The bytes of the whole block for a text: its own, then filled out with the pad, with the end marker's top bit
    /// set where that's how it ends.
    pub fn to_bytes(&self, text: &str) -> Result<Vec<u8>, Refusal> {
        let (mut bytes, _) = self.rules.encode(text);
        if bytes.len() > self.len {
            return Err(Refusal::TooLong(bytes.len() - self.len));
        }
        let fill = match self.pad {
            Pad::Zeros if self.end != End::HighBit && self.rules.coding.char_of(0).is_none() => 0,
            _ => self.rules.coding.byte_of(' ').unwrap_or(0),
        };
        bytes.resize(self.len, fill);
        if self.end == End::HighBit
            && let Some(last) = bytes.last_mut()
        {
            *last |= 0x80;
        }
        Ok(bytes)
    }

    /// Read in another coding: the text as it now is, written in this one and read in that, with what it keeps to
    /// learned again.
    pub fn recode(&mut self, text: &str, coding: Coding) -> Result<String, Refusal> {
        let mut bytes = self.to_bytes(text)?;
        if self.end == End::HighBit
            && let Some(last) = bytes.last_mut()
        {
            *last &= 0x7F;
        }
        // Looked at on its own, so a block far into a big file costs nothing extra.
        let found = Found { start: 0, ..self.found() };
        let mut file = bytes;
        if let End::Byte(b) = self.end {
            file.push(b);
        }
        let (start, known) = (self.start, std::mem::take(&mut self.known));
        let Some((mut block, shown)) = Block::open(&file, found, coding) else {
            self.known = known;
            return Ok(text.to_string());
        };
        // What the file holds hasn't changed; only how it's read.
        block.known = known;
        block.start = start;
        *self = block;
        Ok(shown)
    }
}

#[cfg(test)]
#[path = "text_block_tests.rs"]
mod tests;

//! Edits of an RTF file's own text. Nothing here rewrites a file: each edit is a few insertions and deletions at the
//! places in the text where the person is working, so that what isn't touched (every control word and group this
//! program doesn't understand, the font table, WordPad's own habits) stays byte for byte as it was. They're worked out
//! from the reader's atoms (`rtf`) and handed back as `Edit`s on the text's characters, which the window applies to
//! its buffer as one step of undo.

use crate::rtf::{encoding_for, At, Atom, CharFmt, Doc, Kind, ParaFmt};

/// Put `text` in place of the characters from `start` to `end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Edit {
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self { start: at, end: at, text: text.into() }
    }

    pub fn delete(start: usize, end: usize) -> Self {
        Self { start, end, text: String::new() }
    }
}

/// What an operation did to the text, and where the caret and the selection are afterwards (in the new text).
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub edits: Vec<Edit>,
    pub caret: Option<usize>,
    pub selection: Option<(usize, usize)>,
}

/// Puts edits in order, keeping the order of insertions made at one place.
pub fn sorted(mut edits: Vec<Edit>) -> Vec<Edit> {
    edits.sort_by_key(|edit| (edit.start, edit.end));
    edits
}

/// The text with the edits made.
#[cfg(test)]
pub fn apply(chars: &[char], edits: &[Edit]) -> Vec<char> {
    let edits = sorted(edits.to_vec());
    let mut out = Vec::with_capacity(chars.len() + 16);
    let mut at = 0;
    for edit in &edits {
        let start = edit.start.max(at);
        out.extend_from_slice(&chars[at.min(chars.len())..start.min(chars.len())]);
        out.extend(edit.text.chars());
        at = edit.end.max(start);
    }
    out.extend_from_slice(&chars[at.min(chars.len())..]);
    out
}

/// Where a place of the old text is in the new. A place inside what was replaced goes to the end of its new text;
/// a place at an insertion goes after it if `after` is true and before it if not.
pub fn map_place(pos: usize, edits: &[Edit], after: bool) -> usize {
    let mut shift: isize = 0;
    for edit in &sorted(edits.to_vec()) {
        let new_len = edit.text.chars().count() as isize;
        if edit.end <= pos && !(edit.start == edit.end && edit.start == pos && !after) {
            shift += new_len - (edit.end - edit.start) as isize;
        } else if edit.start < pos && pos < edit.end {
            return (edit.start as isize + shift + new_len).max(0) as usize;
        } else if edit.start >= pos {
            break;
        }
    }
    (pos as isize + shift).max(0) as usize
}

// ---------------------------------------------------------------------------------------------------------------
// Characters and control words

/// What a character is written as: itself if it's plain, `\'hh` in the file's code page if it can be, `\uN?` if not.
pub fn escape(doc: &Doc, text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let encoding = encoding_for(doc.codepage);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\t' => out.push_str("\\tab "),
            '\n' => out.push_str("\\par\n"),
            '\r' => {}
            c if (' '..='~').contains(&c) => out.push(c),
            c if (c as u32) < 0x20 => {}
            c => {
                let mut buffer = [0u8; 4];
                let (bytes, _, unmappable) = encoding.encode(c.encode_utf8(&mut buffer));
                if !unmappable && bytes.len() == 1 && bytes[0] >= 0x80 {
                    out.push_str(&format!("\\'{:02x}", bytes[0]));
                } else {
                    let mut units = [0u16; 2];
                    for unit in c.encode_utf16(&mut units) {
                        out.push_str(&format!("\\u{}?", *unit as i16));
                    }
                }
            }
        }
    }
    out
}

/// Whether text put at this place would run into a control word before it, which isn't ended by a space.
pub fn needs_space(doc: &Doc, at: usize) -> bool {
    let Some(before) = at.checked_sub(1).and_then(|n| doc.chars.get(n)) else { return false };
    if !(before.is_ascii_alphanumeric() || *before == '-') {
        return false;
    }
    doc.atoms.iter().rev().find(|a| a.end == at).is_some_and(|a| a.word.is_some() && !matches!(a.kind, Kind::Char(_) | Kind::Text))
        || doc.atoms.iter().rev().find(|a| a.end == at).is_some_and(|a| matches!(a.kind, Kind::Char(_)) && a.word.is_some())
}

fn atom_index_ending_at_or_before(doc: &Doc, pos: usize) -> usize {
    doc.atoms.partition_point(|a| a.end <= pos)
}

fn atom_index_starting_at_or_after(doc: &Doc, pos: usize) -> usize {
    doc.atoms.partition_point(|a| a.start < pos)
}

/// A character change for text: what a button of the bar asks of the selected text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharChange {
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Strike(bool),
    Super(bool),
    Sub(bool),
    Font(i32),
    /// In half points.
    Size(i32),
    /// An index into the colour table (0 is automatic).
    Colour(i32),
    Highlight(i32),
}

impl CharChange {
    pub fn words(self) -> String {
        match self {
            Self::Bold(on) => if on { "\\b" } else { "\\b0" }.to_string(),
            Self::Italic(on) => if on { "\\i" } else { "\\i0" }.to_string(),
            Self::Underline(on) => if on { "\\ul" } else { "\\ulnone" }.to_string(),
            Self::Strike(on) => if on { "\\strike" } else { "\\strike0" }.to_string(),
            Self::Super(on) => if on { "\\super" } else { "\\nosupersub" }.to_string(),
            Self::Sub(on) => if on { "\\sub" } else { "\\nosupersub" }.to_string(),
            Self::Font(n) => format!("\\f{n}"),
            Self::Size(n) => format!("\\fs{n}"),
            Self::Colour(n) => format!("\\cf{n}"),
            Self::Highlight(n) => format!("\\highlight{n}"),
        }
    }

    /// Whether text with this format already has what the change asks for.
    pub fn already(self, fmt: &CharFmt) -> bool {
        match self {
            Self::Bold(on) => fmt.bold == on,
            Self::Italic(on) => fmt.italic == on,
            Self::Underline(on) => fmt.underline == on,
            Self::Strike(on) => fmt.strike == on,
            Self::Super(on) => (fmt.script == 1) == on,
            Self::Sub(on) => (fmt.script == -1) == on,
            Self::Font(n) => fmt.font == n,
            Self::Size(n) => fmt.size == n,
            Self::Colour(n) => fmt.fg == n,
            Self::Highlight(n) => fmt.bg == n,
        }
    }
}

const FORMAT_WORDS: &[&str] = &["b", "i", "ul", "ulnone", "uld", "uldb", "ulw", "strike", "striked", "f", "fs", "cf", "highlight", "super", "sub", "nosupersub", "plain", "cb", "lang", "langfe", "kerning", "expnd"];

impl Doc {
    /// The format of the characters shown at or just before a place (what typing there would have).
    pub fn format_at(&self, pos: usize) -> CharFmt {
        // A text atom the place is inside counts too, so look at everything that starts before the place.
        let index = atom_index_starting_at_or_after(self, pos);
        let mut found = None;
        for atom in self.atoms[..index].iter().rev() {
            if atom.visible() {
                found = Some(atom.fmt);
                break;
            }
            if matches!(atom.kind, Kind::Par | Kind::Cell) {
                break;
            }
        }
        if let Some(fmt) = found {
            return fmt;
        }
        // At the start of a paragraph: the first thing shown after it, or the paragraph's own mark.
        let index = atom_index_starting_at_or_after(self, pos);
        for atom in &self.atoms[index..] {
            if atom.visible() {
                return atom.fmt;
            }
            if matches!(atom.kind, Kind::Par | Kind::Cell) {
                return atom.fmt;
            }
        }
        self.atoms.last().map_or(CharFmt::plain(self.default_font), |a| a.fmt)
    }

    /// The text that's shown from one place to another, with a line break between paragraphs: what copying takes.
    pub fn plain_text(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let start = atom_index_ending_at_or_before(self, from);
        for atom in &self.atoms[start..] {
            if atom.start >= to {
                break;
            }
            match &atom.kind {
                Kind::Text if !atom.fmt.hidden => {
                    let (a, b) = (atom.start.max(from), atom.end.min(to));
                    out.extend(&self.chars[a..b]);
                }
                Kind::Char(text) if !atom.fmt.hidden && atom.start >= from && atom.end <= to => out.push_str(text),
                Kind::Par if atom.start >= from => out.push('\n'),
                Kind::Cell if atom.start >= from => out.push('\t'),
                Kind::Row if atom.start >= from => out.push('\n'),
                _ => {}
            }
        }
        out
    }

    // -----------------------------------------------------------------------------------------------------------
    // Typing and deleting

    /// Text typed or pasted at a place. `with` is the format it is to have if it isn't to have what's there already
    /// (Bold turned on with nothing selected).
    pub fn insert_text(&self, at: usize, text: &str, with: &[CharChange]) -> Change {
        let mut body = escape(self, text);
        if body.is_empty() {
            return Change::default();
        }
        if !with.is_empty() {
            let words: String = with.iter().map(|change| change.words()).collect();
            body = format!("{{{words} {body}}}");
        } else if needs_space(self, at) && body.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ') {
            body.insert(0, ' ');
        }
        let length = body.chars().count();
        // With a group, the caret goes before its closing brace, so that more typing carries on in it.
        let caret = if with.is_empty() { at + length } else { at + length - 1 };
        Change { edits: vec![Edit::insert(at, body)], caret: Some(caret), selection: None }
    }

    /// The stretches of text to take out for deleting from one place to another: shown text and the ends of paragraphs.
    fn deletions(&self, from: usize, to: usize) -> Vec<(usize, usize)> {
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let first = atom_index_ending_at_or_before(self, from);
        for atom in &self.atoms[first..] {
            if atom.start >= to {
                break;
            }
            let range = match &atom.kind {
                Kind::Text if !atom.fmt.hidden => Some((atom.start.max(from), atom.end.min(to))),
                Kind::Char(_) | Kind::Picture(_) if !atom.fmt.hidden => Some((atom.start, atom.end)),
                Kind::Par if atom.start >= from && atom.end <= to + 1 => Some((atom.start, atom.end)),
                _ => None,
            };
            if let Some((a, b)) = range.filter(|(a, b)| a < b) {
                match ranges.last_mut() {
                    Some(last) if last.1 >= a => last.1 = last.1.max(b),
                    _ => ranges.push((a, b)),
                }
            }
        }
        ranges
    }

    /// A group that nothing is left in, once these are taken out of it, goes too: `{\b }` after the last of its words.
    fn without_empty_groups(&self, ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (a, b) in ranges {
            let before = atom_index_ending_at_or_before(self, a);
            let after = atom_index_starting_at_or_after(self, b);
            let mut range = (a, b);
            if let Some(close) = self.atoms.get(after).filter(|atom| atom.kind == Kind::Close && atom.start == b) {
                let mut i = before;
                while i > 0 {
                    let atom = &self.atoms[i - 1];
                    let formatting = atom.kind == Kind::Hidden && atom.word.as_ref().is_none_or(|(name, _)| FORMAT_WORDS.contains(&name.as_str()));
                    if atom.kind == Kind::Open {
                        range = (atom.start, close.end);
                        break;
                    }
                    if !formatting {
                        break;
                    }
                    i -= 1;
                }
            }
            match out.last_mut() {
                Some(last) if last.1 >= range.0 => last.1 = last.1.max(range.1),
                _ => out.push(range),
            }
        }
        out
    }

    /// Takes out what's shown between two places.
    pub fn delete_range(&self, from: usize, to: usize, tidy: bool) -> Change {
        let ranges = self.deletions(from.min(to), from.max(to));
        let ranges = if tidy { self.without_empty_groups(ranges) } else { ranges };
        if ranges.is_empty() {
            return Change::default();
        }
        let first = ranges[0].0.min(from.min(to));
        let edits: Vec<Edit> = ranges.into_iter().map(|(a, b)| Edit::delete(a, b)).collect();
        let caret = map_place(first, &edits, false);
        Change { edits, caret: Some(caret), selection: None }
    }

    /// Backspace: the one thing shown before the place goes. At the start of a list item that is its mark; at the start
    /// of a paragraph, the end of the paragraph before it, which joins the two.
    pub fn delete_before(&self, pos: usize) -> Change {
        if let Some(at) = self.unit_at(pos) {
            let unit = self.unit(at);
            if let Some(marker) = &unit.marker
                && self.nothing_shown_between(unit.start, pos)
            {
                return self.remove_marker(at, marker.range);
            }
        }
        let index = atom_index_ending_at_or_before(self, pos);
        for atom in self.atoms[..index].iter().rev() {
            match &atom.kind {
                Kind::Text if !atom.fmt.hidden => {
                    let at = atom.end.min(pos);
                    return self.delete_range(at - 1, at, true);
                }
                Kind::Char(_) | Kind::Picture(_) if !atom.fmt.hidden => return self.delete_range(atom.start, atom.end, true),
                Kind::Par => return self.delete_range(atom.start, atom.end, false),
                Kind::Cell | Kind::Row => return Change::default(),
                _ => {}
            }
        }
        Change::default()
    }

    /// Delete: the one thing shown after the place goes.
    pub fn delete_after(&self, pos: usize) -> Change {
        let index = atom_index_ending_at_or_before(self, pos);
        for atom in &self.atoms[index..] {
            match &atom.kind {
                Kind::Text if !atom.fmt.hidden => {
                    let at = atom.start.max(pos);
                    return self.delete_range(at, at + 1, true);
                }
                Kind::Char(_) | Kind::Picture(_) if !atom.fmt.hidden => return self.delete_range(atom.start, atom.end, true),
                Kind::Par => return self.delete_range(atom.start, atom.end, false),
                Kind::Cell | Kind::Row => return Change::default(),
                _ => {}
            }
        }
        Change::default()
    }

    fn nothing_shown_between(&self, from: usize, to: usize) -> bool {
        self.atoms.iter().skip(atom_index_ending_at_or_before(self, from)).take_while(|a| a.start < to).all(|a| !a.visible() || a.start >= to)
    }

    /// Starts a new paragraph at a place. In a list item it's another item (the next number); in an empty one it ends the list.
    pub fn enter(&self, pos: usize) -> Change {
        let mut text = String::from("\\par\n");
        let mut edits = Vec::new();
        if let Some(at) = self.unit_at(pos) {
            let unit = self.unit(at);
            if let Some(marker) = &unit.marker {
                let shown = self.atoms.iter().any(|a| a.visible() && a.start >= unit.start && a.end <= unit.end);
                if !shown {
                    return self.remove_marker(at, marker.range);
                }
                // The next item has the same mark, numbered on.
                let source: String = self.chars[marker.range.0..marker.range.1].iter().collect();
                text.push_str(&if marker.numbered { next_number(&source) } else { source });
            }
        }
        let length = text.chars().count();
        edits.push(Edit::insert(pos, text));
        Change { edits, caret: Some(pos + length), selection: None }
    }

    /// Takes a list mark off a paragraph, and the hanging indent that went with it.
    fn remove_marker(&self, at: At, range: (usize, usize)) -> Change {
        let unit = self.unit(at);
        let mut change = self.set_paragraph(&[at], ParaChange::Indents { left: 0, first: 0 });
        change.edits.push(Edit::delete(range.0, range.1));
        change.edits = sorted(change.edits);
        let caret = map_place(unit.start.max(range.0), &change.edits, false);
        change.caret = Some(caret.max(unit.start.min(range.0)));
        change
    }

    // -----------------------------------------------------------------------------------------------------------
    // Formatting characters

    /// The runs of a selection to wrap: the stretches between the groups the selection cuts across, from the first
    /// shown character to the last in each.
    fn wrap_ranges(&self, from: usize, to: usize) -> Vec<(usize, usize)> {
        let first = atom_index_ending_at_or_before(self, from);
        let mut atoms: Vec<&Atom> = Vec::new();
        for atom in &self.atoms[first..] {
            if atom.start >= to {
                break;
            }
            atoms.push(atom);
        }
        // Groups opened and never closed inside the selection, and closed that were never opened in it, cut it up.
        let mut stack: Vec<usize> = Vec::new();
        let mut cuts: Vec<usize> = Vec::new();
        for (number, atom) in atoms.iter().enumerate() {
            match atom.kind {
                Kind::Open => stack.push(number),
                Kind::Close => {
                    if stack.pop().is_none() {
                        cuts.push(number);
                    }
                }
                Kind::Par | Kind::Cell | Kind::Row if stack.is_empty() => cuts.push(number),
                _ => {}
            }
        }
        cuts.extend(stack);
        cuts.sort_unstable();
        let mut parts = Vec::new();
        let mut begin = 0;
        for cut in cuts.into_iter().chain(std::iter::once(atoms.len())) {
            let mut start = None;
            let mut end = 0;
            for atom in &atoms[begin..cut] {
                if atom.visible() && !matches!(atom.kind, Kind::Picture(_)) {
                    let (a, b) = (atom.start.max(from), atom.end.min(to));
                    if a < b {
                        start.get_or_insert(a);
                        end = b;
                    }
                }
            }
            if let Some(start) = start {
                parts.push((start, end));
            }
            begin = cut + 1;
        }
        parts
    }

    /// Turns a format on or off for the text between two places. `change` says what it is for text that hasn't got it
    /// (`Bold(true)`), and it's undone (`Bold(false)`) if all the text has it already.
    pub fn format_range(&self, from: usize, to: usize, change: CharChange, toggle: Option<CharChange>) -> Change {
        let (from, to) = (from.min(to), from.max(to));
        let parts = self.wrap_ranges(from, to);
        if parts.is_empty() {
            return Change::default();
        }
        let chosen = match toggle {
            Some(off) => {
                let all = parts.iter().all(|(a, b)| self.atoms.iter().skip(atom_index_ending_at_or_before(self, *a)).take_while(|x| x.start < *b).filter(|x| x.visible()).all(|x| change.already(&x.fmt)));
                if all { off } else { change }
            }
            None => change,
        };
        let words = chosen.words();
        let mut edits = Vec::new();
        for (a, b) in &parts {
            edits.push(Edit::insert(*a, format!("{{{words} ")));
            edits.push(Edit::insert(*b, "}".to_string()));
        }
        let new_from = map_place(from, &edits, true);
        let new_to = map_place(to, &edits, false);
        Change { edits, caret: None, selection: Some((new_from, new_to)) }
    }

    /// The number of a font, adding it to the file's font table if it isn't in it, with the edits that does.
    pub fn font_number(&self, name: &str, face: crate::rich_view::Face) -> (i32, Vec<Edit>) {
        if let Some((number, _)) = self.fonts.iter().find(|(_, font)| font.name.eq_ignore_ascii_case(name)) {
            return (*number, Vec::new());
        }
        let number = self.fonts.keys().max().map_or(0, |n| n + 1);
        let family = match face {
            crate::rich_view::Face::Serif => "\\froman",
            crate::rich_view::Face::Fixed => "\\fmodern",
            crate::rich_view::Face::Sans => "\\fswiss",
        };
        let entry = format!("{{\\f{number}{family}\\fcharset0 {name};}}");
        match self.font_table_end {
            Some(at) => (number, vec![Edit::insert(at, entry)]),
            None => (number, vec![Edit::insert(self.header_end, format!("{{\\fonttbl{entry}}}"))]),
        }
    }

    /// The index of a colour in the colour table, adding it if it isn't there.
    pub fn colour_number(&self, rgb: (u8, u8, u8)) -> (i32, Vec<Edit>) {
        if let Some(number) = self.colours.iter().position(|c| *c == Some(rgb)) {
            return (number as i32, Vec::new());
        }
        let entry = format!("\\red{}\\green{}\\blue{};", rgb.0, rgb.1, rgb.2);
        match self.colour_table_end {
            Some(at) => (self.colours.len() as i32, vec![Edit::insert(at, entry)]),
            None => {
                // After the font table, or the header words.
                let at = self.font_table_end.map_or(self.header_end, |end| end + 1);
                (1, vec![Edit::insert(at, format!("{{\\colortbl ;{entry}}}"))])
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Paragraphs

    /// The paragraphs a selection touches.
    pub fn units_between(&self, from: usize, to: usize) -> Vec<At> {
        let (from, to) = (from.min(to), from.max(to));
        let mut found = Vec::new();
        if let Some(first) = self.unit_at(from) {
            let begin = self.order_of(first).unwrap_or(0);
            for (start, at) in &self.order[begin..] {
                if *start > to && !found.is_empty() {
                    break;
                }
                if self.unit(*at).picture.is_none() {
                    found.push(*at);
                }
            }
        }
        found
    }

    /// Changes how paragraphs lie: the paragraph's own control words are set where it has them and put in where it
    /// hasn't, and the paragraph after, if it's been taking its layout from this one, is given back what it had.
    pub fn set_paragraph(&self, which: &[At], change: ParaChange) -> Change {
        let mut edits: Vec<Edit> = Vec::new();
        for at in which {
            let unit = self.unit(*at);
            let new = change.apply(&unit.para);
            if new == unit.para {
                continue;
            }
            let words = para_words(&unit.para, &new);
            self.set_words(*at, &words, &mut edits);
            // The next paragraph keeps what it had.
            if let Some(index) = self.order_of(*at)
                && let Some((_, next)) = self.order.get(index + 1)
                && !which.contains(next)
            {
                let following = self.unit(*next);
                if !following.has_pard && following.picture.is_none() {
                    let reverse = para_words(&new, &unit.para);
                    self.set_words(*next, &reverse, &mut edits);
                }
            }
        }
        Change { edits: sorted(edits), caret: None, selection: None }
    }

    /// Sets control words of a paragraph: each `(names, text)` replaces a word of the paragraph with one of those names,
    /// or goes in after the paragraph's `\pard`.
    fn set_words(&self, at: At, words: &[(&'static [&'static str], String)], edits: &mut Vec<Edit>) {
        let unit = self.unit(at);
        let first = atom_index_starting_at_or_after(self, unit.start);
        let first_shown = self.atoms[first..].iter().position(Atom::visible).map_or(self.atoms.len(), |n| first + n);
        let mut inserted = String::new();
        for (names, text) in words {
            let found = self.atoms[first..first_shown].iter().rev().find(|atom| atom.start < unit.end && atom.word.as_ref().is_some_and(|(name, _)| names.contains(&name.as_str())));
            match found {
                Some(atom) => {
                    let keep_space = self.chars.get(atom.end.wrapping_sub(1)) == Some(&' ');
                    edits.push(Edit { start: atom.start, end: atom.end, text: format!("{text}{}", if keep_space { " " } else { "" }) });
                }
                None => inserted.push_str(text),
            }
        }
        if !inserted.is_empty() {
            let next = self.chars.get(unit.ctrl_at).copied();
            if (!matches!(next, Some('\\' | '{' | '}' | '\r' | '\n')) || !inserted.ends_with(|c: char| c.is_ascii_digit())) && !matches!(next, Some('\\')) {
                inserted.push(' ');
            }
            edits.push(Edit::insert(unit.ctrl_at, inserted));
        }
    }

    /// Makes the paragraphs into a bulleted or numbered list, or takes them out of one if they all are.
    pub fn toggle_list(&self, which: &[At], numbered: bool) -> Change {
        let items: Vec<At> = which.iter().copied().filter(|at| self.unit(*at).picture.is_none() && !self.unit(*at).para.in_table).collect();
        if items.is_empty() {
            return Change::default();
        }
        let all_listed = items.iter().all(|at| self.unit(*at).marker.as_ref().is_some_and(|m| m.numbered == numbered));
        let mut edits: Vec<Edit> = Vec::new();
        if all_listed {
            for at in &items {
                let unit = self.unit(*at);
                if let Some(marker) = &unit.marker {
                    edits.push(Edit::delete(marker.range.0, marker.range.1));
                }
            }
            let mut change = self.set_paragraph(&items, ParaChange::Indents { left: 0, first: 0 });
            change.edits.extend(edits);
            change.edits = sorted(change.edits);
            return change;
        }
        // Fonts for the marks: Symbol for bullets, the paragraph's own for numbers.
        let (symbol, font_edits) = if numbered { (self.default_font, Vec::new()) } else { self.symbol_font() };
        edits.extend(font_edits);
        let mut number = 1;
        let mut shared = Vec::new();
        for at in &items {
            let unit = self.unit(*at);
            if let Some(marker) = &unit.marker {
                edits.push(Edit::delete(marker.range.0, marker.range.1));
            }
            let mark = if numbered {
                let text = format!("{{\\pntext\\f{symbol} {number}.\\tab}}{{\\*\\pn\\pnlvlbody\\pnf{symbol}\\pnindent0\\pnstart1\\pndec{{\\pntxta.}}}}");
                number += 1;
                text
            } else {
                format!("{{\\pntext\\f{symbol}\\'B7\\tab}}{{\\*\\pn\\pnlvlblt\\pnf{symbol}\\pnindent0{{\\pntxtb\\'B7}}}}")
            };
            edits.push(Edit::insert(unit.ctrl_at, mark));
            shared.push(*at);
        }
        let mut change = self.set_paragraph(&shared, ParaChange::Indents { left: 720, first: -360 });
        change.edits.extend(edits);
        change.edits = sorted(change.edits);
        change
    }

    fn symbol_font(&self) -> (i32, Vec<Edit>) {
        if let Some((number, _)) = self.fonts.iter().find(|(_, font)| font.name.eq_ignore_ascii_case("Symbol")) {
            return (*number, Vec::new());
        }
        let number = self.fonts.keys().max().map_or(0, |n| n + 1);
        let entry = format!("{{\\f{number}\\fnil\\fcharset2 Symbol;}}");
        match self.font_table_end {
            Some(at) => (number, vec![Edit::insert(at, entry)]),
            None => (number, vec![Edit::insert(self.header_end, format!("{{\\fonttbl{entry}}}"))]),
        }
    }

    /// Numbers in a numbered list that have got out of step, corrected: each item is one more than the item before it.
    pub fn renumbered(&self) -> Vec<Edit> {
        let mut edits = Vec::new();
        let mut last: Option<(i32, i32, i64)> = None;
        for (_, at) in &self.order {
            let unit = self.unit(*at);
            match unit.marker.as_ref().filter(|m| m.numbered) {
                Some(marker) => {
                    let level = (unit.para.left, unit.para.first);
                    let source = &self.chars[marker.range.0..marker.range.1];
                    let Some((first_digit, digits_end)) = number_span(source) else { continue };
                    let have: i64 = source[first_digit..digits_end].iter().collect::<String>().parse().unwrap_or(1);
                    let want = match last {
                        Some((l, f, n)) if (l, f) == level => n + 1,
                        _ => 1,
                    };
                    if have != want && !marker.text.is_empty() {
                        edits.push(Edit { start: marker.range.0 + first_digit, end: marker.range.0 + digits_end, text: want.to_string() });
                    }
                    last = Some((level.0, level.1, want));
                }
                None => last = None,
            }
        }
        edits
    }

    // -----------------------------------------------------------------------------------------------------------
    // Tables and pictures

    /// A table of rows and columns, as WordPad and Word write one, to go in at the start of a paragraph.
    pub fn table_text(rows: usize, columns: usize, width_twips: i32) -> String {
        let cell = (width_twips / columns.max(1) as i32).max(500);
        let mut header = String::from("\\trowd\\trgaph108\\trleft-108");
        for column in 1..=columns {
            header.push_str(&format!("\\clbrdrt\\brdrs\\brdrw10\\clbrdrl\\brdrs\\brdrw10\\clbrdrb\\brdrs\\brdrw10\\clbrdrr\\brdrs\\brdrw10\\cellx{}", cell * column as i32));
        }
        let mut out = String::new();
        for _ in 0..rows {
            out.push_str(&header);
            out.push('\n');
            for _ in 0..columns {
                out.push_str("\\pard\\intbl\\cell");
            }
            out.push_str("\\row\n");
        }
        out
    }

    /// A row put in after another, with empty cells and the same widths.
    pub fn row_after(&self, item: usize) -> Option<Change> {
        let crate::rtf::Item::Row(row) = self.items.get(item)? else { return None };
        let columns = row.cells.len();
        let mut header = String::from("\\trowd\\trgaph108\\trleft-108");
        for cell in &row.cells {
            header.push_str(&format!("\\clbrdrt\\brdrs\\brdrw10\\clbrdrl\\brdrs\\brdrw10\\clbrdrb\\brdrs\\brdrw10\\clbrdrr\\brdrs\\brdrw10\\cellx{}", cell.right));
        }
        let mut text = format!("\n{header}\n");
        for _ in 0..columns {
            text.push_str("\\pard\\intbl\\cell");
        }
        text.push_str("\\row\n");
        let caret = row.row_end + 1 + header.chars().count() + 1 + "\\pard\\intbl".chars().count();
        Some(Change { edits: vec![Edit::insert(row.row_end, text)], caret: Some(caret), selection: None })
    }

    /// A picture as RTF: its size, and its bytes in hex.
    pub fn picture_text(bytes: &[u8], png: bool, width: u32, height: u32) -> String {
        let mut out = format!("{{\\pict{}\\picw{width}\\pich{height}\\picwgoal{}\\pichgoal{}\n", if png { "\\pngblip" } else { "\\jpegblip" }, width * 15, height * 15);
        for (number, chunk) in bytes.chunks(64).enumerate() {
            if number > 0 {
                out.push('\n');
            }
            for byte in chunk {
                out.push_str(&format!("{byte:02x}"));
            }
        }
        out.push('}');
        out
    }

}

/// The paragraph layout a button of the bar asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParaChange {
    Align(u8),
    /// Moves the left indent by this much, in twips (never past the margin).
    Indent(i32),
    /// Sets the left indent and how much further in the first line goes.
    Indents { left: i32, first: i32 },
    /// The line spacing as a multiple of single (240 is single, 0 as it comes).
    Line(i32),
}

impl ParaChange {
    pub fn apply(self, para: &ParaFmt) -> ParaFmt {
        let mut out = *para;
        match self {
            Self::Align(a) => out.align = a,
            Self::Indent(by) => out.left = (para.left + by).max(0),
            Self::Indents { left, first } => {
                out.left = left;
                out.first = first;
            }
            Self::Line(n) => out.line = n,
        }
        out
    }
}

/// The control words that bring a paragraph from one layout to another, each with the names it may be found under.
fn para_words(old: &ParaFmt, new: &ParaFmt) -> Vec<(&'static [&'static str], String)> {
    let mut words: Vec<(&'static [&'static str], String)> = Vec::new();
    if old.align != new.align {
        words.push((&["ql", "qc", "qr", "qj"], ["\\ql", "\\qc", "\\qr", "\\qj"][new.align.min(3) as usize].to_string()));
    }
    if old.left != new.left {
        words.push((&["li", "lin"], format!("\\li{}", new.left)));
    }
    if old.right != new.right {
        words.push((&["ri", "rin"], format!("\\ri{}", new.right)));
    }
    if old.first != new.first {
        words.push((&["fi"], format!("\\fi{}", new.first)));
    }
    if old.before != new.before {
        words.push((&["sb"], format!("\\sb{}", new.before)));
    }
    if old.after != new.after {
        words.push((&["sa"], format!("\\sa{}", new.after)));
    }
    if old.line != new.line {
        words.push((&["sl"], format!("\\sl{}\\slmult{}", new.line, i32::from(new.line > 0))));
    }
    words
}

/// The text of a list mark with its number made the next one.
fn next_number(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let Some((start, end)) = number_span(&chars) else { return source.to_string() };
    let number: u64 = chars[start..end].iter().collect::<String>().parse().unwrap_or(0);
    format!("{}{}{}", chars[..start].iter().collect::<String>(), number + 1, chars[end..].iter().collect::<String>())
}

/// Where the number is in a list mark such as `{\pntext\f0 12.\tab}`: the digits of the mark's text, not those of its
/// control words (`\f0`).
fn number_span(source: &[char]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i < source.len() {
        if source[i] == '\\' {
            i += 1;
            while i < source.len() && source[i].is_ascii_alphabetic() {
                i += 1;
            }
            while i < source.len() && (source[i].is_ascii_digit() || source[i] == '-') {
                i += 1;
            }
        } else if source[i].is_ascii_digit() {
            let end = i + source[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            return Some((i, end));
        } else {
            i += 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rtf::{parse, Item};

    fn read(text: &str) -> Doc {
        parse(text.chars().collect())
    }

    /// The text after a change.
    fn after(doc: &Doc, change: &Change) -> String {
        apply(&doc.chars, &change.edits).into_iter().collect()
    }

    fn shown(doc: &Doc, number: usize) -> String {
        let unit = doc.unit(doc.order[number].1);
        unit.block.runs.iter().map(|run| match (&run.replace, &run.conceal) {
            (Some(text), _) => text.clone(),
            (None, Some(_)) => String::new(),
            (None, None) => run.text.clone(),
        }).collect()
    }

    /// Where a word is in the text, in characters.
    fn at(text: &str, word: &str) -> usize {
        text[..text.find(word).unwrap()].chars().count()
    }

    const PLAIN: &str = "{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fswiss Arial;}}\r\n{\\colortbl ;\\red255\\green0\\blue0;}\r\n\\pard\\sa200 Hello world\\par\r\n\\pard Second line\\par\r\n}\r\n";

    #[test]
    fn typed_text_is_written_escaped_and_reads_back_as_typed() {
        let doc = read(PLAIN);
        let place = at(PLAIN, " world");
        let change = doc.insert_text(place, "caf\u{e9} \\ {x} \u{20ac} \u{1F600}\ttab", &[]);
        let text = after(&doc, &change);
        assert!(text.contains("caf\\'e9 \\\\ \\{x\\} \\'80 \\u-10179?\\u-8704?\\tab tab world"), "{text}");
        let again = read(&text);
        assert_eq!(shown(&again, 0), "Hellocaf\u{e9} \\ {x} \u{20ac} \u{1F600}      tab world");
        assert_eq!(change.caret, Some(place + "caf\\'e9 \\\\ \\{x\\} \\'80 \\u-10179?\\u-8704?\\tab tab".chars().count()));
        // Everything else is as it was.
        assert_eq!(&text[..PLAIN.find(" world").unwrap()], &PLAIN[..PLAIN.find(" world").unwrap()]);
    }

    #[test]
    fn text_typed_straight_after_a_control_word_gets_a_space_so_it_isnt_read_as_part_of_it() {
        let text = "{\\rtf1\\ansi\\pard\\qc\\par\r\n}";
        let doc = read(text);
        let place = at(text, "\\par\r");
        let change = doc.insert_text(place, "abc", &[]);
        let result = after(&doc, &change);
        assert_eq!(result, "{\\rtf1\\ansi\\pard\\qc abc\\par\r\n}");
        let again = read(&result);
        assert_eq!(shown(&again, 0), "abc");
        assert_eq!(again.unit(again.order[0].1).para.align, 1);
    }

    #[test]
    fn bold_on_a_selection_wraps_the_text_in_a_group_and_toggles_back() {
        let doc = read(PLAIN);
        let (from, to) = (at(PLAIN, "world"), at(PLAIN, "world") + 5);
        let change = doc.format_range(from, to, CharChange::Bold(true), Some(CharChange::Bold(false)));
        let text = after(&doc, &change);
        assert!(text.contains("Hello {\\b world}\\par"), "{text}");
        let again = read(&text);
        let bold: Vec<String> = again.unit(again.order[0].1).block.runs.iter().filter(|r| r.look.strong).map(|r| r.text.clone()).collect();
        assert_eq!(bold, vec!["world".to_string()]);
        // The selection is the same words afterwards.
        let (a, b) = change.selection.unwrap();
        assert_eq!(again.plain_text(a, b), "world");
        // Bold on text that is all bold takes it off.
        let off = again.format_range(a, b, CharChange::Bold(true), Some(CharChange::Bold(false)));
        let text = after(&again, &off);
        assert!(text.contains("{\\b0 world}"), "{text}");
        let last = read(&text);
        assert!(last.unit(last.order[0].1).block.runs.iter().all(|r| !r.look.strong));
    }

    #[test]
    fn a_selection_across_groups_and_paragraphs_wraps_balanced_pieces() {
        let text = "{\\rtf1\\ansi{\\fonttbl{\\f0 Arial;}}\\pard One {\\i two} three\\par\r\n\\pard Four {\\b five}\\par\r\n}";
        let doc = read(text);
        let (from, to) = (at(text, "ne {"), at(text, "ive}") + 2);
        let change = doc.format_range(from, to, CharChange::Underline(true), None);
        let result = after(&doc, &change);
        let braces = |s: &str| (s.matches('{').count() as i32) - (s.matches('}').count() as i32);
        assert_eq!(braces(&result), braces(text), "{result}");
        let again = read(&result);
        assert_eq!(again.order.len(), 3);
        let first = again.unit(again.order[0].1);
        assert!(first.block.runs.iter().filter(|r| !r.text.is_empty()).any(|r| r.look.underline && r.text.contains("ne")));
        let second = again.unit(again.order[1].1);
        let underlined: String = second.block.runs.iter().filter(|r| r.look.underline).map(|r| r.text.clone()).collect();
        assert_eq!(underlined, "Four fiv");
        assert_eq!(shown(&again, 0), "One two three");
    }

    #[test]
    fn a_new_font_and_colour_are_added_to_their_tables_and_found_again() {
        let doc = read(PLAIN);
        let (number, font_edits) = doc.font_number("Georgia", crate::rich_view::Face::Serif);
        assert_eq!(number, 1);
        let (colour, colour_edits) = doc.colour_number((0, 128, 0));
        assert_eq!(colour, 2);
        let (from, to) = (at(PLAIN, "Hello"), at(PLAIN, "Hello") + 5);
        let mut change = doc.format_range(from, to, CharChange::Font(number), None);
        change.edits.extend(font_edits);
        let mut second = doc.format_range(from, to, CharChange::Colour(colour), None);
        second.edits.clear();
        change.edits.extend(colour_edits);
        let text = after(&doc, &change);
        assert!(text.contains("{\\f1\\froman\\fcharset0 Georgia;}}"), "{text}");
        assert!(text.contains("\\red255\\green0\\blue0;\\red0\\green128\\blue0;}"), "{text}");
        let again = read(&text);
        assert_eq!(again.fonts.get(&1).map(|f| f.name.as_str()), Some("Georgia"));
        assert_eq!(again.fonts.get(&1).map(|f| f.face), Some(crate::rich_view::Face::Serif));
        assert_eq!(again.colour(2), Some(eframe::egui::Color32::from_rgb(0, 128, 0)));
        // A colour that's there is found, not added.
        assert!(again.colour_number((255, 0, 0)).1.is_empty());
        // And a table made when there is none.
        let bare = read("{\\rtf1\\ansi\\deff0 Hi\\par}");
        let (n, edits) = bare.font_number("Arial", crate::rich_view::Face::Sans);
        let (c, more) = bare.colour_number((1, 2, 3));
        let mut all = edits;
        all.extend(more);
        let text: String = apply(&bare.chars, &all).into_iter().collect();
        let again = read(&text);
        assert_eq!((n, c), (0, 1));
        assert_eq!(again.fonts.get(&0).map(|f| f.name.as_str()), Some("Arial"));
        assert_eq!(again.colour(1), Some(eframe::egui::Color32::from_rgb(1, 2, 3)));
        assert_eq!(shown(&again, 0), "Hi");
    }

    #[test]
    fn alignment_changes_the_paragraphs_own_words_and_leaves_the_next_as_it_was() {
        let text = "{\\rtf1\\ansi\\pard\\sa200\\qr First\\par\r\nSecond (inherits)\\par\r\n\\pard Third\\par\r\n}";
        let doc = read(text);
        assert_eq!(doc.unit(doc.order[1].1).para.align, 2, "the second takes after the first");
        let units = doc.units_between(at(text, "First"), at(text, "First"));
        let change = doc.set_paragraph(&units, ParaChange::Align(1));
        let result = after(&doc, &change);
        assert!(result.contains("\\pard\\sa200\\qc First\\par"), "{result}");
        let again = read(&result);
        let aligns: Vec<u8> = again.order.iter().map(|(_, at)| again.unit(*at).para.align).collect();
        assert_eq!(&aligns[..3], &[1, 2, 0], "{result}");
        // A paragraph with no such words has them put in after its pard.
        let third = doc.units_between(at(text, "Third"), at(text, "Third"));
        let result = after(&doc, &doc.set_paragraph(&third, ParaChange::Align(2)));
        assert!(result.contains("\\pard \\qr Third") || result.contains("\\pard\\qr Third") || result.contains("\\pard \\qr  Third"), "{result}");
        assert_eq!(read(&result).unit(read(&result).order[2].1).para.align, 2);
    }

    #[test]
    fn indents_and_line_spacing_are_set_as_words() {
        let doc = read(PLAIN);
        let units = doc.units_between(at(PLAIN, "Hello"), at(PLAIN, "Hello"));
        let result = after(&doc, &doc.set_paragraph(&units, ParaChange::Indent(720)));
        let again = read(&result);
        assert_eq!(again.unit(again.order[0].1).para.left, 720);
        assert_eq!(again.unit(again.order[1].1).para.left, 0);
        let result = after(&again, &again.set_paragraph(&units, ParaChange::Indent(-360)));
        assert_eq!(read(&result).unit(read(&result).order[0].1).para.left, 360);
        let result = after(&doc, &doc.set_paragraph(&units, ParaChange::Line(360)));
        let line = read(&result).unit(read(&result).order[0].1).block.para.unwrap().line;
        assert!((line - 1.5).abs() < 0.01);
    }

    #[test]
    fn lists_are_made_continued_numbered_and_taken_off() {
        let doc = read(PLAIN);
        let units = doc.units_between(at(PLAIN, "Hello"), at(PLAIN, "Second"));
        let change = doc.toggle_list(&units, false);
        let text = after(&doc, &change);
        let list = read(&text);
        assert!(list.unit(list.order[0].1).marker.is_some() && list.unit(list.order[1].1).marker.is_some(), "{text}");
        assert_eq!(list.unit(list.order[0].1).block.marker.as_ref().map(|m| m.0.as_str()), Some("\u{2022}"));
        assert_eq!(list.unit(list.order[0].1).para.left, 720);
        assert_eq!(list.fonts.values().filter(|f| f.name == "Symbol").count(), 1);
        // Enter at the end of an item carries the list on.
        let end = list.unit(list.order[0].1).end;
        let entered = after(&list, &list.enter(end));
        let continued = read(&entered);
        assert_eq!(continued.order.len(), list.order.len() + 1, "{entered}");
        assert!(continued.unit(continued.order[1].1).marker.is_some());
        assert_eq!(shown(&continued, 0), "Hello world");
        assert_eq!(shown(&continued, 1), "");
        // Enter in an empty item ends the list.
        let empty_end = continued.unit(continued.order[1].1).end;
        let ended = after(&continued, &continued.enter(empty_end));
        let finished = read(&ended);
        assert!(finished.unit(finished.order[1].1).marker.is_none(), "{ended}");
        assert_eq!(finished.unit(finished.order[1].1).para.left, 0);
        // Taking the list off puts the paragraphs back.
        let units = list.units_between(0, list.unit(list.order[1].1).end);
        let off = after(&list, &list.toggle_list(&units, false));
        let plain = read(&off);
        assert!(plain.order.iter().all(|(_, at)| plain.unit(*at).marker.is_none() && plain.unit(*at).para.left == 0), "{off}");
        assert_eq!(shown(&plain, 0), "Hello world");
        // Numbers count on and are put right when they're out of step.
        let numbered = after(&doc, &doc.toggle_list(&doc.units_between(at(PLAIN, "Hello"), at(PLAIN, "Second")), true));
        let numbers = read(&numbered);
        let marks: Vec<String> = numbers.order.iter().filter_map(|(_, at)| numbers.unit(*at).block.marker.as_ref().map(|m| m.0.clone())).collect();
        assert_eq!(marks, vec!["1.".to_string(), "2.".to_string()]);
        let wrong = numbered.replacen("2.", "7.", 1);
        let wrong_doc = read(&wrong);
        let fixed = after(&wrong_doc, &Change { edits: wrong_doc.renumbered(), caret: None, selection: None });
        assert_eq!(fixed, numbered);
    }

    #[test]
    fn deleting_takes_out_shown_text_and_joins_paragraphs_and_tidies_empty_groups() {
        let text = "{\\rtf1\\ansi\\pard Ab{\\b c}d\\par\r\n\\pard Next\\par\r\n}";
        let doc = read(text);
        // Backspace after the c: the bold group is empty and goes with it.
        let c = at(text, "c}");
        let change = doc.delete_before(c + 1);
        let result = after(&doc, &change);
        assert_eq!(result, "{\\rtf1\\ansi\\pard Abd\\par\r\n\\pard Next\\par\r\n}");
        // Backspace at the start of a paragraph joins it to the one before.
        let start = at(text, "Next");
        let joined = after(&doc, &doc.delete_before(start));
        let again = read(&joined);
        assert_eq!(again.order.len(), 2, "{joined}");
        assert_eq!(shown(&again, 0), "AbcdNext");
        // Delete at the end of a paragraph does the same.
        let end = at(text, "d\\par") + 1;
        assert_eq!(after(&doc, &doc.delete_after(end)), joined);
        // A selection across both takes the shown text, keeping the groups it cuts through balanced.
        let selected = after(&doc, &doc.delete_range(at(text, "b{") + 1, at(text, "ext"), true));
        let again = read(&selected);
        assert_eq!(shown(&again, 0), "Abext");
        let balance = |s: &str| (s.matches('{').count() as i32) - (s.matches('}').count() as i32);
        assert_eq!(balance(&selected), balance(text));
        // A picture and an escape go whole.
        let escaped = read("{\\rtf1\\ansi caf\\'e9 \\u8364? x\\par}");
        let place = at("{\\rtf1\\ansi caf\\'e9 \\u8364? x\\par}", " \\u8364");
        let change = escaped.delete_before(place);
        assert_eq!(after(&escaped, &change), "{\\rtf1\\ansi caf \\u8364? x\\par}");
    }

    #[test]
    fn backspace_at_the_start_of_a_list_item_takes_the_mark_off() {
        let doc = read(PLAIN);
        let list_text = after(&doc, &doc.toggle_list(&doc.units_between(at(PLAIN, "Hello"), at(PLAIN, "Hello")), false));
        let list = read(&list_text);
        let unit = list.unit(list.order[0].1);
        let start = unit.start + 1;
        let off = after(&list, &list.delete_before(start.max(unit.start)));
        let plain = read(&off);
        assert!(plain.unit(plain.order[0].1).marker.is_none(), "{off}");
        assert_eq!(shown(&plain, 0), "Hello world");
    }

    #[test]
    fn what_isnt_understood_survives_every_edit_around_it() {
        let text = "{\\rtf1\\ansi{\\fonttbl{\\f0 Arial;}}{\\*\\unknown secret {\\nested words}}\\pard Before{\\*\\also kept} after \\weird123 text\\par\r\n{\\info{\\title Not shown}}\\pard Next\\par\r\n}";
        let doc = read(text);
        let keep = ["{\\*\\unknown secret {\\nested words}}", "{\\*\\also kept}", "\\weird123 ", "{\\info{\\title Not shown}}"];
        let changes = [
            doc.insert_text(at(text, "Before"), "X", &[]),
            doc.insert_text(at(text, " after"), "Y", &[]),
            doc.format_range(at(text, "Before"), at(text, "text") + 4, CharChange::Italic(true), None),
            doc.set_paragraph(&doc.units_between(at(text, "Before"), at(text, "Before")), ParaChange::Align(1)),
            doc.toggle_list(&doc.units_between(0, text.chars().count()), true),
            doc.delete_range(at(text, "Before"), at(text, "Next"), true),
            doc.enter(at(text, " after")),
        ];
        for change in &changes {
            let result = after(&doc, change);
            for piece in keep {
                if piece == "{\\*\\also kept}" && change.edits.iter().any(|e| e.end > e.start && e.start <= at(text, "{\\*\\also")) {
                    // A deletion across it is allowed to leave it where the deleted text was.
                }
                assert!(result.contains(piece), "lost {piece} in {result}");
            }
        }
    }

    #[test]
    fn a_table_is_put_in_that_reads_back_as_a_row_of_cells_and_a_row_can_be_added() {
        let text = "{\\rtf1\\ansi\\pard Before\\par\r\n\\pard After\\par\r\n}";
        let doc = read(text);
        let place = at(text, "\\par\r\n\\pard After");
        let table = Doc::table_text(2, 3, 9000);
        let result = after(&doc, &Change { edits: vec![Edit::insert(place, format!("\\par\n{table}\\pard "))], caret: None, selection: None });
        let again = read(&result);
        let rows: Vec<&crate::rtf::Row> = again.items.iter().filter_map(|i| if let Item::Row(r) = i { Some(r) } else { None }).collect();
        assert_eq!(rows.len(), 2, "{result}");
        assert_eq!(rows[0].cells.len(), 3);
        assert_eq!(rows[0].cells[2].right, 9000);
        // Text typed in a cell stays in it.
        let first_cell = rows[0].cells[1].units[0].end;
        let typed = after(&again, &again.insert_text(first_cell, "mid", &[]));
        let with_text = read(&typed);
        let Item::Row(row) = &with_text.items.iter().find(|i| matches!(i, Item::Row(_))).unwrap() else { panic!() };
        assert_eq!(row.cells.iter().map(|c| shown_unit(&c.units[0])).collect::<Vec<_>>(), vec!["", "mid", ""]);
        // A row after the first.
        let item = again.items.iter().position(|i| matches!(i, Item::Row(_))).unwrap();
        let grown = after(&again, &again.row_after(item).unwrap());
        let more = read(&grown);
        assert_eq!(more.items.iter().filter(|i| matches!(i, Item::Row(_))).count(), 3, "{grown}");
        assert!((0..more.order.len()).any(|n| shown(&more, n) == "After"));
    }

    fn shown_unit(unit: &crate::rtf::Unit) -> String {
        unit.block.runs.iter().map(|run| run.replace.clone().or_else(|| run.conceal.is_none().then(|| run.text.clone())).unwrap_or_default()).collect()
    }

    #[test]
    fn a_picture_goes_in_as_hex_and_comes_out_as_the_same_bytes() {
        let bytes: Vec<u8> = (0..=255u8).chain(0..=100u8).collect();
        let mut png = vec![0x89, b'P', b'N', b'G'];
        png.extend(&bytes);
        let text = Doc::picture_text(&png, true, 40, 20);
        let doc = read(&format!("{{\\rtf1\\ansi Hi {text} there\\par}}"));
        let picture = doc.order.iter().map(|(_, at)| doc.unit(*at)).find_map(|u| u.picture.clone()).unwrap();
        assert_eq!(crate::rtf::picture_bytes(&doc, &picture), png);
        assert_eq!(crate::rtf::picture_size(&picture), (40, 20));
    }

    #[test]
    fn plain_text_is_what_is_shown_between_two_places() {
        let doc = read("{\\rtf1\\ansi\\pard Hello {\\b big} caf\\'e9\\par\r\n\\pard Next\\par}");
        let all = doc.plain_text(0, doc.chars.len());
        assert_eq!(all, "Hello big caf\u{e9}\nNext\n");
        assert_eq!(doc.plain_text(at("{\\rtf1\\ansi\\pard Hello {\\b big} caf\\'e9", "big") + 1, at("{\\rtf1\\ansi\\pard Hello {\\b big} caf\\'e9", "caf") + 2), "ig ca");
    }

    #[test]
    fn the_format_at_a_place_is_that_of_the_text_before_it() {
        let text = "{\\rtf1\\ansi\\pard Plain {\\b bold}\\par}";
        let doc = read(text);
        assert!(!doc.format_at(at(text, "bold")).bold, "at the start of the bold, it's the plain before");
        assert!(doc.format_at(at(text, "bold") + 2).bold);
        assert!(doc.format_at(at(text, "bold") + 4).bold, "at the end of it, typing carries on bold");
    }
}

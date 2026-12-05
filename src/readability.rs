//! Readability of English prose: Flesch Reading Ease, the Flesch-Kincaid grade, sentence and word lengths, reading
//! time, and the longest and hardest sentences with where each is. No window here (see `readability_host`).
//!
//! The formulas are for English only. Markdown's markup (and a file's front matter, code blocks, tables and links'
//! addresses) is blanked out first, character for character, so that every place found is a place in the file.

use crate::words::syllables;

/// A place in the text: a line and a column (in characters), both counted from 0.
pub type Place = (usize, usize);

/// One sentence, with what's needed to rate it and to go to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub from: Place,
    /// Just after its last character.
    pub to: Place,
    pub words: usize,
    pub syllables: usize,
    /// The first words of it, for a list.
    pub start: String,
}

impl Sentence {
    /// Flesch Reading Ease for this sentence alone.
    pub fn ease(&self) -> f64 {
        flesch(self.words, 1, self.syllables)
    }

    /// Whether a sentence is hard enough to mark: a Reading Ease under 30 with at least a dozen words (a short
    /// sentence's score swings too wildly to trust), or any of 40 words or more.
    pub fn is_very_hard(&self) -> bool {
        (self.words >= 12 && self.ease() < 30.0) || self.words >= 40
    }
}

/// What's counted for a text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub words: usize,
    pub sentences: usize,
    pub paragraphs: usize,
    pub syllables: usize,
    /// Letters (and digits) in words, for the average word length.
    pub letters: usize,
    pub list: Vec<Sentence>,
}

/// A reading speed for silent reading of non-fiction, and for reading aloud, in words a minute.
pub const SILENT_WPM: f64 = 238.0;
pub const ALOUD_WPM: f64 = 150.0;

pub fn flesch(words: usize, sentences: usize, syllables: usize) -> f64 {
    if words == 0 || sentences == 0 {
        return 0.0;
    }
    let (w, s, y) = (words as f64, sentences as f64, syllables as f64);
    206.835 - 1.015 * (w / s) - 84.6 * (y / w)
}

pub fn grade(words: usize, sentences: usize, syllables: usize) -> f64 {
    if words == 0 || sentences == 0 {
        return 0.0;
    }
    let (w, s, y) = (words as f64, sentences as f64, syllables as f64);
    0.39 * (w / s) + 11.8 * (y / w) - 15.59
}

/// How a Reading Ease score reads, in the usual bands.
pub fn band(ease: f64) -> &'static str {
    match ease {
        e if e >= 90.0 => "Very easy",
        e if e >= 80.0 => "Easy",
        e if e >= 70.0 => "Fairly easy",
        e if e >= 60.0 => "Plain English",
        e if e >= 50.0 => "Fairly difficult",
        e if e >= 30.0 => "Difficult",
        _ => "Very difficult",
    }
}

impl Report {
    pub fn ease(&self) -> f64 {
        flesch(self.words, self.sentences, self.syllables)
    }

    pub fn grade(&self) -> f64 {
        grade(self.words, self.sentences, self.syllables)
    }

    pub fn words_per_sentence(&self) -> f64 {
        if self.sentences == 0 { 0.0 } else { self.words as f64 / self.sentences as f64 }
    }

    pub fn letters_per_word(&self) -> f64 {
        if self.words == 0 { 0.0 } else { self.letters as f64 / self.words as f64 }
    }

    pub fn syllables_per_word(&self) -> f64 {
        if self.words == 0 { 0.0 } else { self.syllables as f64 / self.words as f64 }
    }

    /// Minutes to read it silently, and to read it aloud.
    pub fn minutes_silent(&self) -> f64 {
        self.words as f64 / SILENT_WPM
    }

    pub fn minutes_aloud(&self) -> f64 {
        self.words as f64 / ALOUD_WPM
    }

    /// The longest sentences, longest first.
    pub fn longest(&self, n: usize) -> Vec<&Sentence> {
        let mut all: Vec<&Sentence> = self.list.iter().collect();
        all.sort_by(|a, b| b.words.cmp(&a.words).then(a.from.cmp(&b.from)));
        all.truncate(n);
        all
    }

    /// The hardest sentences (the lowest Reading Ease), hardest first. Sentences of fewer than eight words are
    /// left out: their score says little.
    pub fn hardest(&self, n: usize) -> Vec<&Sentence> {
        let mut all: Vec<&Sentence> = self.list.iter().filter(|s| s.words >= 8).collect();
        all.sort_by(|a, b| a.ease().partial_cmp(&b.ease()).unwrap_or(std::cmp::Ordering::Equal).then(a.from.cmp(&b.from)));
        all.truncate(n);
        all
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Markdown out of the way
// ---------------------------------------------------------------------------------------------------------------

/// What a line is, as far as sentences go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Blank,
    Prose,
    /// A heading or a list item: its own sentence, whether or not it ends in a full stop.
    Item,
}

/// The lines with everything that isn't prose blanked to spaces (never removed, so columns stay true), and what
/// each line is.
fn clean(lines: &[String], markdown: bool, at_start: bool) -> Vec<(Vec<char>, Kind)> {
    let mut out = Vec::with_capacity(lines.len());
    let mut fence: Option<String> = None;
    let mut front = markdown && at_start && lines.first().is_some_and(|l| l.trim_end() == "---" || l.trim_end() == "+++");
    for (i, line) in lines.iter().enumerate() {
        let mut chars: Vec<char> = line.chars().collect();
        if !markdown {
            let kind = if chars.iter().all(|c| c.is_whitespace()) { Kind::Blank } else { Kind::Prose };
            out.push((chars, kind));
            continue;
        }
        let trimmed = line.trim();
        let blank_all = |chars: &mut Vec<char>| chars.iter_mut().for_each(|c| *c = ' ');
        if front {
            if i > 0 && (trimmed == "---" || trimmed == "..." || trimmed == "+++") {
                front = false;
            }
            blank_all(&mut chars);
            out.push((chars, Kind::Blank));
            continue;
        }
        if let Some(open) = &fence {
            if trimmed.starts_with(open.as_str()) {
                fence = None;
            }
            blank_all(&mut chars);
            out.push((chars, Kind::Blank));
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(trimmed.chars().take(3).collect());
            blank_all(&mut chars);
            out.push((chars, Kind::Blank));
            continue;
        }
        let rule = trimmed.len() >= 3 && trimmed.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) && trimmed.chars().filter(|c| *c != ' ').count() >= 3;
        if trimmed.is_empty() || rule || trimmed.starts_with('|') || trimmed.starts_with("<!--") {
            blank_all(&mut chars);
            out.push((chars, Kind::Blank));
            continue;
        }
        let mut kind = Kind::Prose;
        // A heading's hashes, a quote's arrows, a list's bullet or number.
        let mut at = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
        while chars.get(at) == Some(&'>') {
            chars[at] = ' ';
            at += 1;
            while chars.get(at) == Some(&' ') {
                at += 1;
            }
        }
        let hashes = chars[at..].iter().take_while(|c| **c == '#').count();
        if (1..=6).contains(&hashes) && chars.get(at + hashes).is_none_or(|c| *c == ' ') {
            chars[at..at + hashes].iter_mut().for_each(|c| *c = ' ');
            kind = Kind::Item;
        } else if let Some(width) = list_marker(&chars[at..]) {
            chars[at..at + width].iter_mut().for_each(|c| *c = ' ');
            kind = Kind::Item;
            // A task's box.
            let rest: String = chars[at + width..].iter().take(4).collect();
            if rest.starts_with("[ ] ") || rest.starts_with("[x] ") || rest.starts_with("[X] ") {
                chars[at + width..at + width + 3].iter_mut().for_each(|c| *c = ' ');
            }
        }
        inline(&mut chars);
        if chars.iter().all(|c| c.is_whitespace()) {
            kind = Kind::Blank;
        }
        out.push((chars, kind));
    }
    out
}

/// How wide a list bullet or number is, with the space after it.
fn list_marker(chars: &[char]) -> Option<usize> {
    match chars {
        ['-' | '*' | '+', ' ', ..] => Some(2),
        _ => {
            let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
            (1..=9).contains(&digits).then_some(()).and(chars.get(digits)).filter(|c| matches!(c, '.' | ')')).and(chars.get(digits + 1)).filter(|c| **c == ' ').map(|_| digits + 2)
        }
    }
}

/// Inline markup: code, images, the addresses of links, bare web addresses, HTML tags, emphasis marks.
fn inline(chars: &mut [char]) {
    let n = chars.len();
    let blank = |chars: &mut [char], from: usize, to: usize| {
        let to = to.min(chars.len());
        chars[from..to].iter_mut().for_each(|c| *c = ' ');
    };
    let mut i = 0;
    while i < n {
        match chars[i] {
            '`' => {
                let ticks = chars[i..].iter().take_while(|c| **c == '`').count();
                let close = (i + ticks..n).find(|&j| chars[j..].iter().take_while(|c| **c == '`').count() >= ticks && (j == 0 || chars[j - 1] != '`'));
                let end = close.map_or(i + ticks, |j| j + ticks);
                blank(chars, i, end);
                i = end;
            }
            '!' if chars.get(i + 1) == Some(&'[') => {
                // An image: all of it goes.
                if let Some(end) = link_end(chars, i + 1) {
                    blank(chars, i, end);
                    i = end;
                } else {
                    i += 1;
                }
            }
            '[' => {
                // A link: its words stay, its brackets and address go.
                if let Some(close) = chars[i..].iter().position(|c| *c == ']').map(|p| i + p)
                    && matches!(chars.get(close + 1), Some('(') | Some('['))
                    && let Some(end) = link_end(chars, i)
                {
                    chars[i] = ' ';
                    blank(chars, close, end);
                    i = end;
                } else {
                    chars[i] = ' ';
                    i += 1;
                }
            }
            ']' => {
                chars[i] = ' ';
                i += 1;
            }
            '<' => {
                if let Some(close) = chars[i..].iter().position(|c| *c == '>').map(|p| i + p)
                    && chars.get(i + 1).is_some_and(|c| c.is_alphabetic() || *c == '/' || *c == '!')
                    && close - i < 200
                {
                    blank(chars, i, close + 1);
                    i = close + 1;
                } else {
                    i += 1;
                }
            }
            'h' if (chars[i..].starts_with(&['h', 't', 't', 'p', 's', ':', '/', '/']) || chars[i..].starts_with(&['h', 't', 't', 'p', ':', '/', '/'])) && (i == 0 || !chars[i - 1].is_alphanumeric()) => {
                let end = chars[i..].iter().position(|c| c.is_whitespace() || *c == ')' || *c == '>').map_or(n, |p| i + p);
                blank(chars, i, end);
                i = end;
            }
            '*' | '_' | '~' => {
                // Emphasis: a run of marks that isn't inside a word (snake_case stays whole).
                let inside = i > 0 && i + 1 < n && chars[i - 1].is_alphanumeric() && chars[i + 1].is_alphanumeric() && chars[i] == '_';
                if !inside {
                    chars[i] = ' ';
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
}

/// Where a link starting at its `[` ends, after its `(address)` or `[reference]`.
fn link_end(chars: &[char], open: usize) -> Option<usize> {
    let close = chars[open..].iter().position(|c| *c == ']').map(|p| open + p)?;
    let (opener, closer) = match chars.get(close + 1)? {
        '(' => ('(', ')'),
        '[' => ('[', ']'),
        _ => return None,
    };
    let _ = opener;
    let end = chars[close + 2..].iter().position(|c| *c == closer).map(|p| close + 2 + p)?;
    Some(end + 1)
}

// ---------------------------------------------------------------------------------------------------------------
// Sentences
// ---------------------------------------------------------------------------------------------------------------

/// Short forms whose full stop doesn't end a sentence.
const ABBREVIATIONS: &[&str] = &["mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "mt", "vs", "etc", "eg", "ie", "cf", "no", "fig", "vol", "col", "gen", "capt", "lt", "sgt", "rev", "hon", "inc", "ltd", "co", "approx", "dept", "est", "ed", "al", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Token {
    Word,
    Stop,
    Other,
}

struct Cell {
    ch: char,
    at: Place,
    token: Token,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Reads the text: sentences with their counts, paragraphs, words and syllables. `lines` are the lines as the person
/// reads them (see `TextFormat::readable_text`); the first is line `first_line` of the file, and starts at column
/// `first_col`. `markdown` says to leave its markup, front matter and code out.
pub fn analyse(lines: &[String], first_line: usize, first_col: usize, markdown: bool) -> Report {
    let cleaned = clean(lines, markdown, first_line == 0 && first_col == 0);
    let mut report = Report::default();
    let mut paragraph: Vec<Cell> = Vec::new();
    let mut in_paragraph = false;
    let flush = |cells: &mut Vec<Cell>, report: &mut Report| {
        sentences_of(cells, report);
        cells.clear();
    };
    for (i, (chars, kind)) in cleaned.iter().enumerate() {
        let line = first_line + i;
        if *kind == Kind::Blank {
            flush(&mut paragraph, &mut report);
            in_paragraph = false;
            continue;
        }
        if !in_paragraph {
            report.paragraphs += 1;
            in_paragraph = true;
        }
        let offset = if i == 0 { first_col } else { 0 };
        if *kind == Kind::Item {
            // A heading or list item stands alone, and so does what's after it.
            flush(&mut paragraph, &mut report);
        }
        for (col, &ch) in chars.iter().enumerate() {
            paragraph.push(Cell { ch, at: (line, col + offset), token: Token::Other });
        }
        paragraph.push(Cell { ch: '\n', at: (line, chars.len() + offset), token: Token::Other });
        if *kind == Kind::Item {
            flush(&mut paragraph, &mut report);
        }
    }
    flush(&mut paragraph, &mut report);
    report
}

/// Splits one paragraph's characters into sentences and counts each.
fn sentences_of(cells: &mut [Cell], report: &mut Report) {
    // Tokens: words are runs of letters and digits with apostrophes inside; stops are . ! ? and the ellipsis.
    let n = cells.len();
    let mut i = 0;
    while i < n {
        let c = cells[i].ch;
        if is_word_char(c) {
            let start = i;
            while i < n && (is_word_char(cells[i].ch) || ((cells[i].ch == '\'' || cells[i].ch == '\u{2019}') && i > start && i + 1 < n && is_word_char(cells[i + 1].ch))) {
                i += 1;
            }
            cells[start..i].iter_mut().for_each(|cell| cell.token = Token::Word);
            continue;
        }
        if matches!(c, '.' | '!' | '?' | '\u{2026}') {
            cells[i].token = Token::Stop;
        }
        i += 1;
    }
    let word_runs = |from: usize, to: usize| -> Vec<(usize, usize)> {
        let mut runs = Vec::new();
        let mut i = from;
        while i < to {
            if cells[i].token == Token::Word {
                let start = i;
                while i < to && cells[i].token == Token::Word {
                    i += 1;
                }
                runs.push((start, i));
            } else {
                i += 1;
            }
        }
        runs
    };
    // Where sentences end: after a stop (and any closing quotes or brackets) followed by space and then a capital,
    // a quotation mark or a number, or by the paragraph's end. Not after an abbreviation or an initial.
    let mut ends: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < n {
        if cells[i].token != Token::Stop {
            i += 1;
            continue;
        }
        let mut stop_end = i + 1;
        while stop_end < n && (cells[stop_end].token == Token::Stop) {
            stop_end += 1;
        }
        let mut after = stop_end;
        while after < n && matches!(cells[after].ch, '"' | '\'' | '\u{201D}' | '\u{2019}' | ')' | ']' | '*' | '_') {
            after += 1;
        }
        let at_end = after >= n || cells[after..].iter().all(|c| c.ch.is_whitespace());
        let spaced = after < n && cells[after].ch.is_whitespace();
        let mut ends_here = at_end;
        if spaced && !at_end {
            let next = cells[after..].iter().find(|c| !c.ch.is_whitespace() && !matches!(c.ch, '"' | '\'' | '\u{201C}' | '\u{2018}' | '(' | '['));
            ends_here = next.is_some_and(|c| !c.ch.is_lowercase());
        }
        if ends_here && cells[i].ch == '.' && stop_end == i + 1 && after == stop_end {
            // The word before the full stop: an abbreviation or a lone initial doesn't end a sentence.
            let word_end = i;
            let mut word_start = word_end;
            while word_start > 0 && is_word_char(cells[word_start - 1].ch) {
                word_start -= 1;
            }
            let word: String = cells[word_start..word_end].iter().map(|c| c.ch.to_ascii_lowercase()).collect();
            let initial = word.chars().count() == 1 && cells[word_start].ch.is_uppercase();
            let before_stop = word_start > 0 && cells[word_start - 1].ch == '.';
            if !at_end && (initial || ABBREVIATIONS.contains(&word.as_str()) || before_stop && word.len() <= 2) {
                ends_here = false;
            }
        }
        if ends_here {
            ends.push(after);
        }
        i = after.max(i + 1);
    }
    if ends.last() != Some(&n) {
        ends.push(n);
    }
    let mut from = 0;
    for end in ends {
        let runs = word_runs(from, end);
        from = end;
        if runs.is_empty() {
            continue;
        }
        let (mut words, mut syl) = (0, 0);
        for &(a, z) in &runs {
            let text: String = cells[a..z].iter().map(|c| c.ch).collect();
            words += 1;
            report.letters += text.chars().filter(|c| c.is_alphanumeric()).count();
            syl += if text.chars().any(|c| c.is_alphabetic()) { syllables(&text.replace('\u{2019}', "'")).max(1) } else { text.chars().count().div_ceil(2).max(1) };
        }
        let first = runs[0].0;
        // The sentence's last character: its stop if it has one, else its last word.
        let mut last = runs[runs.len() - 1].1;
        let mut j = last;
        while j < end && (cells[j].token == Token::Stop || matches!(cells[j].ch, '"' | '\'' | '\u{201D}' | '\u{2019}' | ')' | ']' | '*' | '_')) {
            j += 1;
            last = j;
        }
        let start: String = cells[first..runs.iter().map(|r| r.1).take(8).next_back().unwrap_or(first)].iter().map(|c| if c.ch == '\n' { ' ' } else { c.ch }).collect();
        let more = runs.len() > 8;
        let to = cells[last - 1].at;
        report.words += words;
        report.syllables += syl;
        report.sentences += 1;
        report.list.push(Sentence { from: cells[first].at, to: (to.0, to.1 + 1), words, syllables: syl, start: if more { format!("{start}\u{2026}") } else { start } });
    }
}

/// The parts of a sentence on one line, as columns: from, to (not included), for marking in the text.
pub fn part_on_line(sentence: &Sentence, line: usize, line_chars: usize) -> Option<(usize, usize)> {
    if line < sentence.from.0 || line > sentence.to.0 {
        return None;
    }
    let from = if line == sentence.from.0 { sentence.from.1 } else { 0 };
    let to = if line == sentence.to.0 { sentence.to.1 } else { line_chars };
    (to > from).then_some((from, to))
}

/// Counts words alone, quickly, as the foot of the distraction-free page shows them.
pub fn count_words(lines: impl Iterator<Item = impl AsRef<str>>) -> usize {
    let mut total = 0;
    for line in lines {
        let mut inside = false;
        for c in line.as_ref().chars() {
            let part = c.is_alphanumeric() || (inside && (c == '\'' || c == '\u{2019}'));
            if part && !inside {
                total += 1;
            }
            inside = part;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    #[test]
    fn counts_sentences_words_and_paragraphs() {
        let r = analyse(&lines("The cat sat on the mat. It was happy!\n\nWhy is that? Nobody knows."), 0, 0, false);
        assert_eq!(r.sentences, 4);
        assert_eq!(r.words, 14);
        assert_eq!(r.paragraphs, 2);
        assert_eq!(r.list[1].from, (0, 24));
        assert_eq!(r.list[2].from, (2, 0));
    }

    #[test]
    fn abbreviations_and_decimals_do_not_end_sentences() {
        let r = analyse(&lines("Mr. Smith paid 3.50 for it, e.g. a pie. Then he left."), 0, 0, false);
        assert_eq!(r.sentences, 2);
        let r = analyse(&lines("J. R. Tolkien wrote it. Fine."), 0, 0, false);
        assert_eq!(r.sentences, 2);
        let r = analyse(&lines("Wait... what was that? Nothing."), 0, 0, false);
        assert_eq!(r.sentences, 2);
        let r = analyse(&lines("He said \"stop.\" Then he stopped."), 0, 0, false);
        assert_eq!(r.sentences, 2);
    }

    #[test]
    fn flesch_of_a_known_sentence() {
        // "The cat sat on the mat." 6 words, 6 syllables: 206.835 - 1.015 * 6 - 84.6 * 1 = 116.145
        let r = analyse(&lines("The cat sat on the mat."), 0, 0, false);
        assert_eq!((r.words, r.sentences, r.syllables), (6, 1, 6));
        assert!((r.ease() - 116.145).abs() < 0.01);
        assert!((r.grade() - (0.39 * 6.0 + 11.8 - 15.59)).abs() < 0.01);
        assert_eq!(band(116.0), "Very easy");
        assert_eq!(band(10.0), "Very difficult");
    }

    #[test]
    fn markdown_markup_and_front_matter_do_not_count() {
        let text = "---\ntitle: A long title here\ntags: [a, b]\n---\n\n# Heading\n\nSome **bold** words and a [link](https://example.com/very/long/path) here.\n\n```rust\nlet x = 1;\n```\n\n- first item\n- second item\n\n![picture](a.png)\n\n| a | b |\n|---|---|\n\nSee `code here` now and http://example.org/x please.\n";
        let r = analyse(&lines(text), 0, 0, true);
        // Heading (1 word), prose (7), two items (2 and 2), prose (4: See now and please).
        assert_eq!(r.words, 1 + 7 + 2 + 2 + 4, "{r:?}");
        assert_eq!(r.sentences, 5);
        // Without markdown's rules the same text counts a lot more.
        assert!(analyse(&lines(text), 0, 0, false).words > r.words);
        // A place found is a place in the file.
        assert_eq!(r.list[1].from, (7, 0));
        assert_eq!(r.list[2].from, (13, 2));
    }

    #[test]
    fn selections_start_where_they_were_taken() {
        let r = analyse(&lines("two. Three four."), 10, 7, false);
        assert_eq!(r.list[0].from, (10, 7));
        assert_eq!(r.list[1].from, (10, 12));
    }

    #[test]
    fn longest_and_hardest_are_listed_in_order() {
        let text = "Go now. The extraordinarily complicated administrative responsibilities overwhelmed the unfortunate representatives completely. We went home after the game and had some tea with the old friends.";
        let r = analyse(&lines(text), 0, 0, false);
        assert_eq!(r.longest(1)[0].words, 14);
        assert_eq!(r.hardest(1)[0].from, (0, 8));
        assert!(r.hardest(5).iter().all(|s| s.words >= 8));
    }

    #[test]
    fn very_hard_sentences_are_long_or_dense() {
        let dense = analyse(&lines("The extraordinarily complicated administrative responsibilities overwhelmed the unfortunate representatives, notwithstanding considerable organisational reorganisation."), 0, 0, false);
        assert!(dense.list[0].is_very_hard());
        let easy = analyse(&lines("The cat sat on the mat and the dog sat on the log and the bird sat on the wall."), 0, 0, false);
        assert!(!easy.list[0].is_very_hard());
    }

    #[test]
    fn a_sentence_over_lines_has_a_part_on_each() {
        let r = analyse(&lines("First half of it\nand the rest of it. Next."), 0, 0, false);
        assert_eq!(r.list[0].from, (0, 0));
        assert_eq!(part_on_line(&r.list[0], 0, 16), Some((0, 16)));
        assert_eq!(part_on_line(&r.list[0], 1, 28), Some((0, 19)));
        assert_eq!(part_on_line(&r.list[0], 2, 4), None);
    }

    #[test]
    fn empty_text_is_all_zeros() {
        let r = analyse(&[], 0, 0, true);
        assert_eq!((r.words, r.sentences, r.paragraphs), (0, 0, 0));
        assert_eq!(r.ease(), 0.0);
        assert!(r.longest(3).is_empty());
    }

    #[test]
    fn quick_word_count() {
        assert_eq!(count_words(["Don't stop, can't stop", "", "  x1 y"].iter()), 6);
    }
}

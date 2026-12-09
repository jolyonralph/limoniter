//! A range of pages as people write it: `3-7, 12`, `12A-14`, `9-` (from page 9 to the end), `-5` (up to page 5).
//! Pages of a locked script can carry letters (`12A` comes after `12`, before `13`), so a page is compared as its
//! number and then its letters.

/// A page's place in the order: its number, then how many letters follow it (A is 1, B is 2).
pub type Key = (u64, usize);

/// The pages asked for, as stretches of the order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spans {
    spans: Vec<(Key, Key)>,
}

fn key_of(word: &str) -> Option<Key> {
    let word = word.trim();
    let end = word.find(|c: char| !c.is_ascii_digit()).unwrap_or(word.len());
    let number: u64 = word[..end].parse().ok()?;
    let letters = &word[end..];
    if !letters.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let count = letters.to_ascii_uppercase().chars().fold(0usize, |n, c| n * 26 + (c as usize - 'A' as usize + 1));
    Some((number, count))
}

impl Spans {
    /// Reads a range. Nothing written (or only spaces) means every page, which is `None`. The pages are numbered as
    /// they are on the sheet. A range ending in a plain number takes in that page's A-pages, and a page asked for
    /// alone is only that page.
    pub fn parse(text: &str) -> Result<Option<Spans>, String> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        let mut spans = Vec::new();
        for part in text.split([',', ';']) {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let bad = || crate::i18n::tf!("\"{part}\" isn't a page or a range of pages. Write them like 3-7, 12.");
            let span = match part.split_once(['-', '\u{2013}', '\u{2014}']) {
                None => {
                    let key = key_of(part).ok_or_else(bad)?;
                    (key, key)
                }
                Some((from, to)) => {
                    let start = if from.trim().is_empty() { (0, 0) } else { key_of(from).ok_or_else(bad)? };
                    let end = if to.trim().is_empty() {
                        (u64::MAX, usize::MAX)
                    } else {
                        let key = key_of(to).ok_or_else(bad)?;
                        if key.1 == 0 { (key.0, usize::MAX) } else { key }
                    };
                    if end < start {
                        return Err(crate::i18n::tf!("\"{part}\" goes backwards. Write the earlier page first."));
                    }
                    (start, end)
                }
            };
            spans.push(span);
        }
        if spans.is_empty() {
            return Err(crate::i18n::tr("Write the pages like 3-7, 12, or leave it empty for all of them.").to_string());
        }
        Ok(Some(Spans { spans }))
    }

    /// Whether a page is asked for.
    pub fn includes(&self, key: Key) -> bool {
        self.spans.iter().any(|(from, to)| *from <= key && key <= *to)
    }
}

/// The key of a page given as the number on the sheet, with its letters if it's a locked script's.
pub fn key_of_label(label: &str) -> Key {
    key_of(label).unwrap_or((0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(text: &str, labels: &[&str]) -> Vec<String> {
        let spans = Spans::parse(text).unwrap().unwrap();
        labels.iter().filter(|l| spans.includes(key_of_label(l))).map(|l| l.to_string()).collect()
    }

    #[test]
    fn ranges_and_single_pages_are_read_like_a_printer_dialog() {
        let all: Vec<String> = (1..=15).map(|n| n.to_string()).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        assert_eq!(pages("3-7, 12", &all), ["3", "4", "5", "6", "7", "12"]);
        assert_eq!(pages("3\u{2013}5", &all), ["3", "4", "5"], "an en dash too");
        assert_eq!(pages("13-", &all), ["13", "14", "15"]);
        assert_eq!(pages("-2", &all), ["1", "2"]);
        assert_eq!(pages(" 2 ; 4 ", &all), ["2", "4"]);
        assert_eq!(Spans::parse("  ").unwrap(), None, "nothing written is every page");
    }

    #[test]
    fn a_locked_scripts_lettered_pages_sort_between_their_numbers() {
        let labels = ["11", "12", "12A", "12B", "13", "13A", "14"];
        assert_eq!(pages("12", &labels), ["12"], "a page alone is only that page");
        assert_eq!(pages("12A", &labels), ["12A"]);
        assert_eq!(pages("12-13", &labels), ["12", "12A", "12B", "13", "13A"], "a range ending in a number takes in its A-pages");
        assert_eq!(pages("12A-13", &labels), ["12A", "12B", "13", "13A"]);
        assert_eq!(pages("12-12B", &labels), ["12", "12A", "12B"]);
    }

    #[test]
    fn what_isnt_a_range_is_said_so() {
        assert!(Spans::parse("three").is_err());
        assert!(Spans::parse("7-3").is_err());
        assert!(Spans::parse("1-2-3").is_err());
        assert!(Spans::parse(",").is_err());
        assert!(Spans::parse("4-x").is_err());
    }
}

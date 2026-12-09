//! What a script keeps once it is shared: revisions (the colours, the `*` in the margin, the date at the head of a
//! page), and what locking does (scene numbers and page numbers that stay put while the text changes).
//!
//! Everything is kept in the Fountain text, so nothing is lost by moving the file:
//! - A revised element carries a note at the end of its last line, `[[rev: Blue]]`.
//! - The title page has a key `Revisions` with a line for each revision issued, in order (`Blue, 9 Dec 2026`), and a
//!   key `Locked: yes` once the script is locked. Neither is printed on the title page.
//! - A locked script has a note of its own before the first element of each page, `[[page 12]]`. Text added to a
//!   page that is already full runs on to the next sheet as `12A`, a scene added between 12 and 13 is `12A`, and a
//!   scene or page that was deleted shows as OMITTED, so that numbers never move and never get reused.
//!
//! What changed since the last revision is found by comparing the script with the text it had when the last
//! revision was issued; that text is kept beside the script in a file ending `.rev` (see `screenplay_host`).

use crate::screenplay::{Element, Kind, Script};

/// The colours of the revision sets, in the order the film industry issues them.
pub const COLOURS: [&str; 8] = ["Blue", "Pink", "Yellow", "Green", "Goldenrod", "Buff", "Salmon", "Cherry"];

/// A revision that has been issued.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    /// `Blue`, or `2nd Blue` in the second round.
    pub name: String,
    /// The date as it was written, or empty.
    pub date: String,
}

impl Revision {
    /// What is printed at the head of a revised page: `Blue Revision, 9 Dec 2026`.
    pub fn header(&self) -> String {
        if self.date.is_empty() { format!("{} Revision", self.name) } else { format!("{} Revision, {}", self.name, self.date) }
    }
}

fn ordinal(n: usize) -> String {
    let tail = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{tail}")
}

/// The name of the nth revision: 0 is the white original, 1 to 8 are Blue to Cherry, and then each round comes again
/// (`2nd Blue`, `2nd Pink`, and so on).
pub fn set_name(n: usize) -> String {
    if n == 0 {
        return "White".to_string();
    }
    let (round, colour) = ((n - 1) / COLOURS.len() + 1, COLOURS[(n - 1) % COLOURS.len()]);
    if round == 1 { colour.to_string() } else { format!("{} {colour}", ordinal(round)) }
}

/// The colour a revision's name stands for, without the `2nd` of a later round.
fn colour_word(name: &str) -> &str {
    let name = name.trim();
    match name.split_once(' ') {
        Some((first, rest)) if first.chars().next().is_some_and(|c| c.is_ascii_digit()) => rest.trim(),
        _ => name,
    }
}

/// The colour of the paper a revision is printed on, as Final Draft shows it.
pub fn page_colour(name: &str) -> (u8, u8, u8) {
    match colour_word(name).to_lowercase().as_str() {
        "blue" => (0xC6, 0xED, 0xFE),
        "pink" => (0xFD, 0xCC, 0xD4),
        "yellow" => (0xFD, 0xFF, 0xAB),
        "green" => (0xD1, 0xFE, 0xD0),
        "goldenrod" => (0xFA, 0xCD, 0x39),
        "buff" => (0xFC, 0xED, 0x9D),
        "salmon" => (0xF8, 0xAE, 0x8E),
        "cherry" => (0xFB, 0xA4, 0xB4),
        "tan" => (0xFD, 0xF1, 0xC7),
        _ => (0xFF, 0xFF, 0xFF),
    }
}

/// The colour Final Draft marks revised text with, as it writes it in a file (`#RRRRGGGGBBBB`).
pub fn mark_colour(name: &str) -> &'static str {
    match colour_word(name).to_lowercase().as_str() {
        "blue" => "#00000000FFFF",
        "pink" => "#FFFF0000FFFF",
        "yellow" => "#A0A0A0A00000",
        "green" => "#000080800000",
        "goldenrod" => "#CCCC7F7F3232",
        "buff" => "#8E8E6B6B2323",
        "salmon" => "#A7A742424242",
        "cherry" => "#D5D523236B6B",
        "tan" => "#DBDB93937070",
        _ => "#000000000000",
    }
}

/// The page colour as Final Draft writes it in a file.
pub fn page_colour_text(name: &str) -> String {
    let (r, g, b) = page_colour(name);
    format!("#{r:02X}{r:02X}{g:02X}{g:02X}{b:02X}{b:02X}")
}

// ---- What the title page holds ----

fn title_value<'a>(script: &'a Script, key: &str) -> Option<&'a str> {
    script.title.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
}

/// Whether a title key is one of those this module keeps its books in, which the title page doesn't print.
pub fn is_hidden_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("revisions") || key.eq_ignore_ascii_case("locked")
}

/// Whether the script has been locked.
pub fn locked(script: &Script) -> bool {
    title_value(script, "locked").is_some_and(|v| v.trim().to_lowercase().starts_with("yes"))
}

/// The revisions issued, oldest first: those written in the title page, then any an element names that isn't there.
pub fn revisions(script: &Script) -> Vec<Revision> {
    let mut out: Vec<Revision> = Vec::new();
    for line in title_value(script, "revisions").unwrap_or("").lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, date) = line.split_once(',').map_or((line, ""), |(n, d)| (n.trim(), d.trim()));
        out.push(Revision { name: name.to_string(), date: date.to_string() });
    }
    for e in &script.elements {
        if let Some(name) = &e.revision
            && !out.iter().any(|r| r.name.eq_ignore_ascii_case(name))
        {
            out.push(Revision { name: name.clone(), date: String::new() });
        }
    }
    out
}

/// How far down the list a revision is (the first is 0), if it's there.
pub fn rank(list: &[Revision], name: &str) -> Option<usize> {
    list.iter().position(|r| r.name.eq_ignore_ascii_case(name))
}

/// The name the next revision would have.
pub fn next_name(script: &Script) -> String {
    set_name(revisions(script).len() + 1)
}

// ---- Locked scene numbers ----

/// The letters after a number: A, B... Z, AA, AB...
fn letters(n: usize) -> String {
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    out.iter().rev().collect()
}

/// A number's own digits, at its start: `12` from `12A`.
fn digits(number: &str) -> &str {
    let end = number.find(|c: char| !c.is_ascii_digit()).unwrap_or(number.len());
    &number[..end]
}

/// How many letters a number ends in, as a count (`A` is 1, `B` 2, `AA` 27), or 0.
fn letter_count(number: &str) -> usize {
    number[digits(number).len()..].chars().filter(|c| c.is_ascii_uppercase()).fold(0, |n, c| n * 26 + (c as usize - 'A' as usize + 1))
}

/// A script as its pages and its scene list should see it: if it's locked, the scenes added since get numbers that
/// fit between their neighbours (`12A`), and a heading reading OMITTED stands where a numbered scene was deleted.
/// An unlocked script is returned as it is.
pub fn numbered(script: &Script) -> Script {
    if !locked(script) {
        return script.clone();
    }
    let mut out = script.clone();
    // The numbers the scenes have, with the numbers of whole scenes that are in use.
    let mut used: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    for e in out.elements.iter().filter(|e| e.kind == Kind::SceneHeading) {
        if let Some(n) = e.scene_number.as_deref().and_then(|n| digits(n).parse::<u64>().ok()) {
            used.insert(n);
        }
    }
    // Give the scenes without a number one that follows the scene before.
    let mut last: Option<String> = None;
    let mut before_first = 0usize;
    for i in 0..out.elements.len() {
        if out.elements[i].kind != Kind::SceneHeading {
            continue;
        }
        match out.elements[i].scene_number.clone() {
            Some(number) => last = Some(number),
            None => {
                let number = match &last {
                    Some(previous) => format!("{}{}", digits(previous), letters(letter_count(previous) + 1)),
                    None => {
                        // Ahead of the first numbered scene: A1, B1.
                        before_first += 1;
                        let first = out.elements.iter().find_map(|e| (e.kind == Kind::SceneHeading).then(|| e.scene_number.as_deref().map(|n| digits(n).to_string())).flatten()).unwrap_or_else(|| "1".to_string());
                        format!("{}{first}", letters(before_first))
                    }
                };
                out.elements[i].scene_number = Some(number.clone());
                last = Some(number);
            }
        }
    }
    // Whole numbers below the highest that nobody has any more were omitted.
    let Some(&highest) = used.iter().next_back() else { return out };
    let mut inserts: Vec<(usize, Element)> = Vec::new();
    for gone in (1..highest).filter(|n| !used.contains(n)) {
        let at = out.elements.iter().position(|e| e.kind == Kind::SceneHeading && e.scene_number.as_deref().and_then(|n| digits(n).parse::<u64>().ok()).is_some_and(|n| n > gone));
        if let Some(at) = at {
            let mut heading = Element::new(Kind::SceneHeading, "OMITTED", out.elements[at].line);
            heading.scene_number = Some(gone.to_string());
            inserts.push((at, heading));
        }
    }
    for (at, heading) in inserts.into_iter().rev() {
        out.elements.insert(at, heading);
    }
    out
}

// ---- Page marks ----

/// The page number a note names, if it's a locked page's mark: `page 12`, `page 12A`.
pub fn page_label(e: &Element) -> Option<String> {
    if e.kind != Kind::Note {
        return None;
    }
    let rest = e.text.trim().strip_prefix("page ").or_else(|| e.text.trim().strip_prefix("Page "))?.trim();
    (!rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric())).then(|| rest.to_uppercase())
}

/// The letters for a page that runs on from a locked one: A, B...
pub fn extra_page_letters(n: usize) -> String {
    letters(n)
}

/// A page number as something to sort and compare: its digits, then its letters. `12A` comes after `12`, before `13`.
#[cfg(test)]
pub fn page_key(label: &str) -> (u64, usize) {
    (digits(label).parse().unwrap_or(0), letter_count(label))
}

// ---- Changing the text ----

fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect()
}

fn is_page_note(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("[[") && t.ends_with("]]") && t[2..t.len() - 2].trim().to_lowercase().starts_with("page ")
}

fn is_whole_note(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("[[") && t.ends_with("]]")
}

/// The end of the source lines a script's title page takes: how many lines from the top it fills.
fn title_lines(lines: &[String], script: &Script) -> usize {
    if script.title.is_empty() { 0 } else { lines.iter().position(|l| l.trim().is_empty()).unwrap_or(lines.len()) }
}

/// Sets a title key's value in the text, which can be several lines (each is written indented under the key).
fn set_title_key(lines: &mut Vec<String>, script: &Script, key: &str, value: &[String]) {
    let end = title_lines(lines, script);
    // Take the key out if it's there, with the indented lines under it.
    let mut i = 0;
    while i < end.min(lines.len()) {
        let is_key = lines[i].split_once(':').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key) && !lines[i].starts_with([' ', '\t']));
        if is_key {
            let mut j = i + 1;
            while j < lines.len() && lines[j].starts_with([' ', '\t']) {
                j += 1;
            }
            lines.drain(i..j);
            break;
        }
        i += 1;
    }
    let end = if script.title.is_empty() { 0 } else { lines.iter().position(|l| l.trim().is_empty()).unwrap_or(lines.len()) };
    let mut put: Vec<String> = Vec::new();
    if value.len() == 1 {
        put.push(format!("{key}: {}", value[0]));
    } else {
        put.push(format!("{key}:"));
        put.extend(value.iter().map(|v| format!("   {v}")));
    }
    if script.title.is_empty() {
        put.push(String::new());
    }
    for (offset, line) in put.into_iter().enumerate() {
        lines.insert(end + offset, line);
    }
}

fn remove_title_key(lines: &mut Vec<String>, script: &Script, key: &str) {
    let end = title_lines(lines, script);
    let mut i = 0;
    while i < end.min(lines.len()) {
        if lines[i].split_once(':').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key) && !lines[i].starts_with([' ', '\t'])) {
            let mut j = i + 1;
            while j < lines.len() && lines[j].starts_with([' ', '\t']) {
                j += 1;
            }
            lines.drain(i..j);
            break;
        }
        i += 1;
    }
    // A title page that held only that key goes with it.
    if lines.first().is_some_and(|l| l.trim().is_empty()) {
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines.remove(0);
        }
    }
}

/// Where each element starts and ends in the text: the first and last line it is written on.
fn spans(lines: &[String], script: &Script) -> Vec<(usize, usize)> {
    script
        .elements
        .iter()
        .enumerate()
        .map(|(k, e)| {
            let stop = script.elements.get(k + 1).map_or(lines.len(), |n| n.line.max(e.line + 1)).min(lines.len());
            let mut last = e.line.min(lines.len().saturating_sub(1));
            for at in (e.line..stop).rev() {
                if !lines[at].trim().is_empty() && !is_whole_note(&lines[at]) {
                    last = at;
                    break;
                }
            }
            (e.line, last.max(e.line))
        })
        .collect()
}

/// Takes a revision's mark off a line.
fn without_mark(line: &str) -> String {
    match line.find("[[rev:") {
        Some(at) => match line[at..].find("]]") {
            Some(end) => format!("{}{}", &line[..at], &line[at + end + 2..]).trim_end().to_string(),
            None => line.to_string(),
        },
        None => line.to_string(),
    }
}

// ---- Locking ----

/// The text with the scenes numbered and each page's number written before its first element, and `Locked: yes`
/// on the title page. The pages are those the script has now, as `layout` makes them.
pub fn lock(text: &str, options: &crate::screenplay_pages::Options) -> String {
    let script = crate::screenplay::parse(text);
    if locked(&script) {
        return text.to_string();
    }
    let mut lines = lines_of(text);
    // Scene numbers: those written stay, the others count on from the scene before.
    let mut edits: Vec<(usize, String)> = Vec::new();
    let mut next = 1u64;
    let mut numbered_script = script.clone();
    for e in numbered_script.elements.iter_mut().filter(|e| e.kind == Kind::SceneHeading) {
        match &e.scene_number {
            Some(number) => {
                if let Ok(n) = digits(number).parse::<u64>() {
                    next = next.max(n + 1);
                }
            }
            None => {
                e.scene_number = Some(next.to_string());
                edits.push((e.line, format!(" #{next}#")));
                next += 1;
            }
        }
    }
    // Where each page begins, found with the numbers in place.
    let pages = crate::screenplay_pages::layout(&numbered_script, options);
    let mut starts: Vec<usize> = Vec::new();
    for page in pages.pages.iter().filter(|p| !p.title_page) {
        let Some(mut element) = page.lines.iter().find_map(|l| l.element) else { continue };
        // A page that begins in the middle of a speech or an action begins that speech or action.
        while element > 0 && matches!(numbered_script.elements[element].kind, Kind::Parenthetical | Kind::Dialogue) {
            element -= 1;
        }
        let at = numbered_script.elements[element].line;
        if starts.last().is_none_or(|last| *last < at) {
            starts.push(at);
        }
    }
    // The scene numbers go on the ends of lines first, which doesn't move any line; then the page marks are put in
    // from the bottom up, so that each is put where the script says its element is.
    for (at, suffix) in &edits {
        if let Some(line) = lines.get_mut(*at) {
            *line = format!("{}{suffix}", without_trailing_space(line));
        }
    }
    for (n, at) in starts.iter().enumerate().rev() {
        if *at <= lines.len() {
            lines.insert(*at, String::new());
            lines.insert(*at, format!("[[page {}]]", n + 1));
        }
    }
    set_title_key(&mut lines, &script, "Locked", &["yes".to_string()]);
    lines.join("\n")
}

fn without_trailing_space(line: &str) -> String {
    // A revision's mark stays at the end, after the number.
    match line.find(" [[rev:") {
        Some(at) => line[..at].trim_end().to_string() + &line[at..],
        None => line.trim_end().to_string(),
    }
}

/// The text with the page marks and `Locked` taken out. The scene numbers stay.
pub fn unlock(text: &str) -> String {
    let script = crate::screenplay::parse(text);
    let mut lines = lines_of(text);
    let mut i = 0;
    while i < lines.len() {
        if is_page_note(&lines[i]) {
            lines.remove(i);
            if lines.get(i).is_some_and(|l| l.trim().is_empty()) {
                lines.remove(i);
            }
        } else {
            i += 1;
        }
    }
    remove_title_key(&mut lines, &script, "Locked");
    lines.join("\n")
}

// ---- Issuing a revision ----

/// What compares for the elements of two scripts: the kind and the words, not where they are in the text.
fn same_element(a: &Element, b: &Element) -> bool {
    let squash = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    a.kind == b.kind && a.dual == b.dual && squash(&a.text) == squash(&b.text)
}

/// For each element of `now`, whether it is new or changed since `base`. Elements that aren't printed (sections,
/// notes, synopses) never count.
pub fn changed(base: &Script, now: &Script) -> Vec<bool> {
    let a: Vec<&Element> = base.elements.iter().filter(|e| e.kind.printed() && e.kind != Kind::PageBreak).collect();
    let b_index: Vec<usize> = (0..now.elements.len()).filter(|k| now.elements[*k].kind.printed() && now.elements[*k].kind != Kind::PageBreak).collect();
    let b: Vec<&Element> = b_index.iter().map(|k| &now.elements[*k]).collect();
    let (mut head, mut tail) = (0, 0);
    while head < a.len() && head < b.len() && same_element(a[head], b[head]) {
        head += 1;
    }
    while tail < a.len() - head && tail < b.len() - head && same_element(a[a.len() - 1 - tail], b[b.len() - 1 - tail]) {
        tail += 1;
    }
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut matched_b = vec![false; mb.len()];
    // The longest run of elements in order that both have, by the usual table, unless it's far too large.
    if !ma.is_empty() && !mb.is_empty() && ma.len().saturating_mul(mb.len()) <= 25_000_000 {
        let width = mb.len() + 1;
        let mut table = vec![0u32; (ma.len() + 1) * width];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                table[i * width + j] = if same_element(ma[i], mb[j]) { table[(i + 1) * width + j + 1] + 1 } else { table[(i + 1) * width + j].max(table[i * width + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() && j < mb.len() {
            if same_element(ma[i], mb[j]) {
                matched_b[j] = true;
                i += 1;
                j += 1;
            } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let mut out = vec![false; now.elements.len()];
    for (n, k) in b_index.iter().enumerate() {
        out[*k] = if n < head || n >= b.len() - tail { false } else { !matched_b[n - head] };
    }
    out
}

/// The text with every element that changed since `base` marked as of the revision, the revision added to the title
/// page, and its date. None if nothing changed, or if the script's title page can't take it.
pub fn issue(text: &str, base: &str, name: &str, date: &str) -> Option<String> {
    let now = crate::screenplay::parse(text);
    let before = crate::screenplay::parse(base);
    let flags = changed(&before, &now);
    if !flags.iter().any(|f| *f) {
        return None;
    }
    let mut lines = lines_of(text);
    let spans = spans(&lines, &now);
    for (k, flag) in flags.iter().enumerate() {
        if *flag {
            let (first, last) = spans[k];
            for line in lines.iter_mut().take(last + 1).skip(first) {
                if line.contains("[[rev:") {
                    *line = without_mark(line);
                }
            }
            if let Some(line) = lines.get_mut(last) {
                *line = format!("{} [[rev: {name}]]", line.trim_end());
            }
        }
    }
    let mut list: Vec<String> = revisions(&now).iter().filter(|r| !r.name.eq_ignore_ascii_case(name)).map(|r| if r.date.is_empty() { r.name.clone() } else { format!("{}, {}", r.name, r.date) }).collect();
    list.push(if date.is_empty() { name.to_string() } else { format!("{name}, {date}") });
    // Tags must go in before the title is touched, because the lines they're on are counted from the top.
    set_title_key(&mut lines, &now, "Revisions", &list);
    Some(lines.join("\n"))
}

/// The date for a revision issued today.
pub fn today() -> String {
    chrono::Local::now().format("%-d %b %Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenplay::parse;
    use crate::screenplay_pages::{Options, layout};

    const SCRIPT: &str = "Title: Kettle\nAuthor: Jo Writer\n\nINT. KITCHEN - DAY\n\nMary pours tea.\n\nMARY\nIt is cold.\n\nEXT. GARDEN - DAY\n\nRain falls.\n\nINT. HALL - NIGHT\n\nA clock ticks.\n";

    #[test]
    fn the_sets_come_in_the_industrys_order_and_then_again() {
        let names: Vec<String> = (0..11).map(set_name).collect();
        assert_eq!(names, ["White", "Blue", "Pink", "Yellow", "Green", "Goldenrod", "Buff", "Salmon", "Cherry", "2nd Blue", "2nd Pink"]);
        assert_eq!(set_name(17), "3rd Blue");
        assert_eq!(set_name(8 * 10 + 1), "11th Blue");
        assert_eq!(page_colour("2nd Pink"), page_colour("Pink"));
        assert_eq!(page_colour_text("Blue"), "#C6C6EDEDFEFE", "as Final Draft writes it");
    }

    #[test]
    fn lock_numbers_the_scenes_and_the_pages_and_unlock_takes_the_pages_away() {
        let locked_text = lock(SCRIPT, &Options::default());
        let script = parse(&locked_text);
        assert!(locked(&script));
        let numbers: Vec<_> = script.elements.iter().filter(|e| e.kind == Kind::SceneHeading).map(|e| e.scene_number.clone().unwrap()).collect();
        assert_eq!(numbers, ["1", "2", "3"]);
        assert!(script.elements.iter().any(|e| page_label(e).as_deref() == Some("1")));
        // The title page doesn't show the books.
        let pages = layout(&script, &Options::default());
        let title = pages.pages[0].rows_text(66, 90).join("\n");
        assert!(title.contains("KETTLE") && !title.contains("Locked") && !title.contains("yes"), "{title}");
        let back = unlock(&locked_text);
        let again = parse(&back);
        assert!(!locked(&again));
        assert!(!again.elements.iter().any(|e| page_label(e).is_some()));
        assert_eq!(again.elements.iter().filter(|e| e.scene_number.is_some()).count(), 3, "the numbers stay");
        // Locking twice changes nothing.
        assert_eq!(lock(&locked_text, &Options::default()), locked_text);
    }

    #[test]
    fn a_scene_added_after_locking_is_a_letter_and_a_deleted_one_is_omitted() {
        let text = lock(SCRIPT, &Options::default());
        // A scene between 1 and 2, and scene 3 taken out.
        let edited = text.replace("EXT. GARDEN - DAY #2#", "INT. PORCH - DAY\n\nA cat.\n\nEXT. GARDEN - DAY #2#").replace("INT. HALL - NIGHT #3#\n\nA clock ticks.", "");
        let script = numbered(&parse(&edited));
        let headings: Vec<(String, String)> = script.elements.iter().filter(|e| e.kind == Kind::SceneHeading).map(|e| (e.scene_number.clone().unwrap(), e.text.clone())).collect();
        assert_eq!(headings[0].0, "1");
        assert_eq!(headings[1], ("1A".to_string(), "INT. PORCH - DAY".to_string()));
        assert_eq!(headings[2].0, "2");
        // Scene 3 was the last: nothing above it, so there's no way to know. A gap in the middle is known.
        let gap = text.replace("EXT. GARDEN - DAY #2#\n\nRain falls.", "").replace("\n\n\n\n", "\n\n");
        let script = numbered(&parse(&gap));
        let numbers: Vec<(String, String)> = script.elements.iter().filter(|e| e.kind == Kind::SceneHeading).map(|e| (e.scene_number.clone().unwrap(), e.text.clone())).collect();
        assert_eq!(numbers.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["1", "2", "3"]);
        assert_eq!(numbers[1].1, "OMITTED");
        // An unlocked script is never touched.
        let plain = parse("INT. A - DAY\n\nx\n\nINT. B - DAY #5#\n\ny\n");
        assert_eq!(numbered(&plain), plain);
    }

    #[test]
    fn more_scenes_in_a_row_count_on_through_the_letters() {
        let text = "Locked: yes\n\nINT. A - DAY #4#\n\nx\n\nINT. B - DAY\n\ny\n\nINT. C - DAY\n\nz\n\nINT. D - DAY #5#\n\nw\n";
        let script = numbered(&parse(text));
        let numbers: Vec<_> = script.elements.iter().filter(|e| e.kind == Kind::SceneHeading).map(|e| e.scene_number.clone().unwrap()).collect();
        // Scenes 1 to 3 aren't there any more, so they're shown as omitted ahead of it.
        assert_eq!(numbers, ["1", "2", "3", "4", "4A", "4B", "5"]);
        let omitted: Vec<_> = script.elements.iter().filter(|e| e.kind == Kind::SceneHeading && e.text == "OMITTED").count().to_string().chars().collect();
        assert_eq!(omitted, ['3']);
        let before = numbered(&parse("Locked: yes\n\nINT. NEW - DAY\n\nx\n\nINT. A - DAY #1#\n\ny\n"));
        assert_eq!(before.elements[0].scene_number.as_deref(), Some("A1"));
    }

    #[test]
    fn a_changed_element_is_found_and_the_revision_marks_it() {
        let locked_text = lock(SCRIPT, &Options::default());
        let edited = locked_text.replace("It is cold.", "It is freezing.").replace("A clock ticks.", "A clock ticks.\n\nA dog barks.");
        let revised = issue(&edited, &locked_text, "Blue", "9 Dec 2026").expect("things changed");
        let script = parse(&revised);
        let marked: Vec<&str> = script.elements.iter().filter(|e| e.revision.is_some()).map(|e| e.text.as_str()).collect();
        assert_eq!(marked, ["It is freezing.", "A dog barks."]);
        assert_eq!(script.elements.iter().find(|e| e.text == "Mary pours tea.").unwrap().revision, None);
        let list = revisions(&script);
        assert_eq!(list, [Revision { name: "Blue".into(), date: "9 Dec 2026".into() }]);
        assert_eq!(list[0].header(), "Blue Revision, 9 Dec 2026");
        // Nothing changed: no revision.
        assert!(issue(&revised, &revised, "Pink", "").is_none());
        // A second revision replaces the mark of the elements it changes again and keeps the others.
        let again = revised.replace("It is freezing.", "It is icy.");
        let pink = parse(&issue(&again, &revised, "Pink", "12 Dec 2026").unwrap());
        assert_eq!(pink.elements.iter().find(|e| e.text == "It is icy.").unwrap().revision.as_deref(), Some("Pink"));
        assert_eq!(pink.elements.iter().find(|e| e.text == "A dog barks.").unwrap().revision.as_deref(), Some("Blue"));
        assert_eq!(revisions(&pink).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Blue", "Pink"]);
        assert_eq!(next_name(&pink), "Yellow");
        // The marks go away with a round trip through Fountain.
        let round = parse(&crate::screenplay::to_fountain(&pink));
        assert_eq!(round.elements.iter().find(|e| e.text == "It is icy.").unwrap().revision.as_deref(), Some("Pink"));
    }

    #[test]
    fn a_marked_dual_speaker_and_a_marked_heading_still_read_as_themselves() {
        let text = "INT. A - DAY #1# [[rev: Blue]]\n\nBOB\nHi. [[rev: Blue]]\n\nAL ^ [[rev: Blue]]\nHello.\n";
        let script = parse(text);
        assert_eq!(script.elements[0].scene_number.as_deref(), Some("1"));
        assert_eq!(script.elements[0].text, "INT. A - DAY");
        assert_eq!(script.elements[0].revision.as_deref(), Some("Blue"));
        assert_eq!(script.elements[2].text, "Hi.");
        assert_eq!(script.elements[2].revision.as_deref(), Some("Blue"));
        assert!(script.elements[3].dual && script.elements[3].revision.is_some());
    }

    #[test]
    fn revised_pages_carry_stars_a_header_and_the_latest_colour() {
        let mut text = String::from("Title: T\n\n");
        for n in 1..=40 {
            text += &format!("INT. ROOM {n} - DAY\n\nSomething happens in room {n}.\n\n");
        }
        let locked_text = lock(&text, &Options::default());
        let edited = locked_text.replace("Something happens in room 3.", "Something odd happens in room 3.");
        let revised = issue(&edited, &locked_text, "Blue", "9 Dec 2026").unwrap();
        let pages = layout(&parse(&revised), &Options::default());
        let starred: Vec<usize> = pages.pages.iter().enumerate().filter(|(_, p)| p.lines.iter().any(|l| l.text() == "*")).map(|(n, _)| n).collect();
        assert_eq!(starred.len(), 1, "one page changed");
        let page = &pages.pages[starred[0]];
        let star = page.lines.iter().find(|l| l.text() == "*").unwrap();
        assert_eq!(star.col, crate::screenplay_pages::STAR_COL);
        let at = star.row;
        let text_line = page.lines.iter().find(|l| l.row == at && l.element.is_some()).unwrap();
        assert!(text_line.text().contains("odd"));
        assert!(page.lines.iter().any(|l| l.row == crate::screenplay_pages::NUMBER_ROW && l.text().starts_with("Blue Revision, 9 Dec 2026")));
        assert_eq!(page.revision.as_ref().map(|r| r.name.as_str()), Some("Blue"));
        for (n, p) in pages.pages.iter().enumerate() {
            if n != starred[0] {
                assert!(p.revision.is_none(), "page {n}");
            }
        }
    }

    #[test]
    fn locked_pages_keep_their_numbers_when_text_grows_and_show_omitted_when_it_goes() {
        let mut text = String::from("Title: T\n\n");
        for n in 1..=40 {
            text += &format!("INT. ROOM {n} - DAY\n\nSomething happens in room {n}.\n\n");
        }
        let locked_text = lock(&text, &Options::default());
        let before = layout(&parse(&locked_text), &Options::default());
        let before_labels: Vec<String> = before.pages.iter().filter_map(|p| p.label.clone()).collect();
        assert!(before_labels.len() >= 4, "{before_labels:?}");
        assert_eq!(before_labels[0], "1");
        assert!(before_labels.iter().all(|l| !l.ends_with(|c: char| c.is_ascii_alphabetic())), "no A-pages yet: {before_labels:?}");
        // Add a lot to the first page: its overflow is page 1A, and 2, 3... stay 2, 3.
        let grown = locked_text.replacen("Something happens in room 1.", &"A long line of new action. ".repeat(60), 1);
        let after = layout(&parse(&grown), &Options::default());
        let labels: Vec<String> = after.pages.iter().filter_map(|p| p.label.clone()).collect();
        assert!(labels.contains(&"1A".to_string()), "{labels:?}");
        for l in &before_labels[1..] {
            assert!(labels.contains(l), "{l} in {labels:?}");
        }
        let shown = after.pages.iter().find(|p| p.label.as_deref() == Some("1A")).unwrap().rows_text(66, 90);
        assert!(shown[crate::screenplay_pages::NUMBER_ROW].trim() == "1A.", "{:?}", shown[crate::screenplay_pages::NUMBER_ROW]);
        // Take everything out of page 2: it stays, as OMITTED.
        let script = parse(&locked_text);
        let marks: Vec<usize> = script.elements.iter().enumerate().filter(|(_, e)| page_label(e).is_some()).map(|(k, _)| k).collect();
        let (from, to) = (script.elements[marks[1]].line, script.elements[marks[2]].line);
        let lines: Vec<&str> = locked_text.split('\n').collect();
        let cut: Vec<&str> = lines[..=from + 1].iter().chain(lines[to..].iter()).copied().collect();
        let omitted = layout(&parse(&cut.join("\n")), &Options::default());
        let second = omitted.pages.iter().find(|p| p.label.as_deref() == Some("2")).expect("page 2 is still there");
        assert!(second.rows_text(66, 90).join("\n").contains("OMITTED"));
    }

    #[test]
    fn page_numbers_sort_with_their_letters() {
        assert!(page_key("12") < page_key("12A"));
        assert!(page_key("12A") < page_key("12B"));
        assert!(page_key("12Z") < page_key("12AA"));
        assert!(page_key("12AA") < page_key("13"));
        assert_eq!(extra_page_letters(1), "A");
        assert_eq!(extra_page_letters(27), "AA");
    }
}

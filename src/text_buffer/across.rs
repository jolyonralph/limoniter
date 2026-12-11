//! Find, Replace and Replace All for a pattern that can match a line break: the lines are joined up with their endings
//! (see `across_lines`) a stretch at a time, and what's found is turned back into lines and columns.

use super::*;
use crate::across_lines as al;

/// What Replace puts for a match: the replacement with its groups filled in.
fn expansion(caps: &Captures, o: &SearchOptions) -> String {
    if o.regex {
        let mut out = String::new();
        caps.expand(&o.replacement_template(), &mut out);
        out
    } else {
        o.replacement.clone()
    }
}

/// Where a search that can match a line break has got to.
pub(super) struct Find {
    plan: al::Plan,
    backward: bool,
    /// 0 from the caret to the end (or the start, going backward), and 1 from the other end back round to the caret.
    phase: u8,
    /// Where the next stretch begins, or going backward the last line it answers for.
    pos: (usize, usize),
    /// Where the search began: the end of the selection, or going backward its start.
    origin: (usize, usize),
}

impl Find {
    pub(super) fn begin(re: &Regex, buffer: &TextBuffer, backward: bool, origin: (usize, usize)) -> Option<Find> {
        al::is_across(re).then(|| Find { plan: al::Plan::for_regex(re, buffer.lines.len(), buffer.lines.is_disk_backed()), backward, phase: 0, pos: if backward { (origin.0, 0) } else { origin }, origin })
    }
}

/// Where a Replace All that can match a line break has got to.
pub(super) struct ReplaceAll {
    plan: al::Plan,
    pos: (usize, usize),
    /// The lines being made from the ones a match touches, which stays open while the next match may be on its last line.
    open: Option<Region>,
    /// The lines that have been made: the first old line, the one after the last, and what goes there.
    done: Vec<(usize, usize, Vec<(String, Eol)>)>,
    not_code: Option<Arc<Vec<Vec<(usize, usize)>>>>,
}

struct Region {
    first: usize,
    last: usize,
    out: al::Out,
    /// How far through the old text the new has got.
    copied: (usize, usize),
}

impl ReplaceAll {
    pub(super) fn begin(re: &Regex, buffer: &TextBuffer, o: &SearchOptions) -> Option<Box<ReplaceAll>> {
        if !al::is_across(re) {
            return None;
        }
        let not_code = o.code_only.map(|marks| {
            let mut in_block = false;
            Arc::new((0..buffer.lines.len()).map(|r| crate::tools::not_code(&buffer.lines.get(r), &marks, &mut in_block)).collect())
        });
        Some(Box::new(ReplaceAll { plan: al::Plan::for_regex(re, buffer.lines.len(), buffer.lines.is_disk_backed()), pos: (0, 0), open: None, done: Vec::new(), not_code }))
    }
}

fn is_skipped(not_code: Option<&Arc<Vec<Vec<(usize, usize)>>>>, line: usize, byte: usize) -> bool {
    not_code.and_then(|lines| lines.get(line)).is_some_and(|ranges| skipped(ranges, byte))
}

impl TextBuffer {
    /// Lines from the first to before the second, joined up with their endings. The last line of a file has none.
    pub(super) fn stretch(&self, first: usize, last: usize) -> al::Stretch {
        let count = self.lines.len();
        let last = last.min(count);
        let mut stretch = al::Stretch::new(first, last >= count);
        for i in first..last {
            stretch.push(&self.lines.get(i), if i + 1 == count { Eol::None } else { self.lines.terminator(i) });
        }
        stretch
    }

    /// The ending a line break put in after this line has: the file's own.
    fn break_eol(&self, line: usize) -> Eol {
        match self.lines.terminator(line) {
            Eol::None => self.lines.insert_eol(),
            eol => eol,
        }
    }

    /// Selects from one line and byte to another.
    pub fn select_span(&mut self, from: (usize, usize), to: (usize, usize)) {
        self.multi.clear();
        self.alt_block = false;
        let (first, last) = (self.lines.get(from.0), self.lines.get(to.0));
        self.anchor_line = from.0;
        self.anchor_col = visual_of(&first, char_of_byte(&first, from.1));
        self.caret_line = to.0;
        self.caret_col = visual_of(&last, char_of_byte(&last, to.1));
        self.desired_col = self.caret_col;
        self.last_kind = None;
        self.reveal = true;
    }

    /// Searches for up to the given time, a stretch of lines at a time, selecting the match if it finds one.
    pub(super) fn find_step_across(&mut self, c: &mut SearchCursor, budget: Duration) -> SearchStep {
        let began = Instant::now();
        let count = self.lines.len();
        let SearchCursor { re, not_code, across, .. } = c;
        let Some(state) = across.as_mut() else {
            return SearchStep::NotFound;
        };
        let skip = |line: usize, byte: usize| not_code.as_ref().and_then(|lines| lines.get(line)).is_some_and(|ranges| skipped(ranges, byte));
        loop {
            let origin = state.origin;
            let mut get = |a: usize, z: usize| self.stretch(a, z);
            if state.backward {
                let (by, after) = if state.phase == 0 { (Some(origin), None) } else { (None, Some(origin)) };
                let pass = al::backward(re, state.plan, state.pos.0, by, after, &skip, &mut get);
                if let Some(&(s, e)) = pass.found.last() {
                    let (start, end) = (pass.stretch.position(s), pass.stretch.position(e));
                    self.select_span(start, end);
                    return SearchStep::Found;
                }
                match pass.next {
                    Some(next) if state.phase == 0 || next.0 >= origin.0 => state.pos = next,
                    Some(_) => return SearchStep::NotFound,
                    None if state.phase == 0 => {
                        state.phase = 1;
                        state.pos = (count.saturating_sub(1), 0);
                    }
                    None => return SearchStep::NotFound,
                }
            } else {
                if state.phase == 1 && state.pos.0 > origin.0 {
                    return SearchStep::NotFound;
                }
                let pass = al::forward(re, state.plan, state.pos, &skip, &mut get);
                if let Some(&(s, e)) = pass.found.first() {
                    let (start, end) = (pass.stretch.position(s), pass.stretch.position(e));
                    // Round again, only matches that start before where the search began count.
                    if state.phase == 1 && start >= origin {
                        return SearchStep::NotFound;
                    }
                    self.select_span(start, end);
                    return SearchStep::Found;
                }
                match pass.next {
                    Some(next) => state.pos = next,
                    None if state.phase == 0 => {
                        state.phase = 1;
                        state.pos = (0, 0);
                    }
                    None => return SearchStep::NotFound,
                }
            }
            if began.elapsed() >= budget {
                let line = if state.backward { count.saturating_sub(state.pos.0) } else { state.pos.0 };
                return SearchStep::Running((line as f32 / (count + 1) as f32).clamp(0.0, 1.0));
            }
        }
    }

    /// Puts a replacement for the text from one place of a stretch to another, as one undoable step, and leaves the caret
    /// after it. Line breaks in the replacement are the file's own.
    pub(super) fn put_replacement(&mut self, stretch: &al::Stretch, from: usize, to: usize, with: &str) {
        let (first, last) = (stretch.position(from).0, stretch.position(to).0);
        let eol = self.break_eol(first);
        let mut out = al::Out::default();
        out.copy(stretch, stretch.starts[first - stretch.first], from);
        out.put(with, eol);
        out.copy(stretch, to, stretch.starts[last - stretch.first + 1]);
        let (rows, endings): (Vec<Arc<str>>, Vec<Eol>) = out.finish().into_iter().map(|(text, eol)| (Arc::from(text), eol)).unzip();
        self.splice_lines_ended(first, last + 1, rows, &endings);
        let parts = al::split_breaks(with);
        let before = stretch.text[stretch.starts[first - stretch.first]..from].chars().count();
        let (line, index) = match parts.as_slice() {
            [only] => (first, before + only.chars().count()),
            [.., end] => (first + parts.len() - 1, end.chars().count()),
            [] => (first, before),
        };
        let line = line.min(self.lines.len() - 1);
        self.caret_line = line;
        self.caret_col = visual_of(&self.lines.get(line), index);
        self.collapse_to_caret();
        self.desired_col = self.caret_col;
    }

    /// Replace for a pattern that can match a line break: the selection is replaced if it is a match, then the next is found.
    pub(super) fn replace_current_across(&mut self, re: &Regex, o: &SearchOptions) -> Result<bool, String> {
        if self.has_selection() && !self.is_block() {
            let (sl, sc, el, ec) = self.stream_bounds();
            let (first, last) = (self.lines.get(sl), self.lines.get(el));
            let (from_byte, to_byte) = (byte_of(&first, index_at_or_before(&first, sc)), byte_of(&last, index_at_or_before(&last, ec)));
            let plan = al::Plan::for_regex(re, self.lines.len(), self.lines.is_disk_backed());
            let stretch = self.stretch(sl, (el + 1).saturating_add(plan.overlap));
            let (from, to) = (stretch.offset(sl, from_byte), stretch.offset(el, to_byte));
            if let Some(caps) = re.captures_at(&stretch.text, from)
                && let Some(whole) = caps.get(0)
                && whole.start() == from
                && whole.end() == to
            {
                let with = expansion(&caps, o);
                self.put_replacement(&stretch, from, to, &with);
            }
        }
        self.find(o)
    }

    /// Puts the lines a Replace All made in place of the old ones.
    fn put_regions(&mut self, regions: Vec<(usize, usize, Vec<(String, Eol)>)>) {
        for (start, end, lines) in regions.into_iter().rev() {
            let rows: Vec<Arc<str>> = lines.iter().map(|(text, _)| Arc::from(text.as_str())).collect();
            self.lines.replace_range(start, end, rows);
            for (k, (_, eol)) in lines.iter().enumerate() {
                if start + k + 1 < self.lines.len() && *eol != Eol::None {
                    self.lines.set_terminator(start + k, *eol);
                }
            }
        }
    }

    /// Replaces for up to the given time, a stretch of lines at a time. Returns the share done, or None when finished.
    pub(super) fn replace_step_across(&mut self, c: &mut ReplaceCursor, budget: Duration) -> Option<f32> {
        let began = Instant::now();
        let count = self.lines.len().max(1);
        let ReplaceCursor { re, options, count: replaced, held, most_held, too_large, across, .. } = c;
        let state = across.as_mut()?;
        let not_code = state.not_code.clone();
        let skip = |line: usize, byte: usize| is_skipped(not_code.as_ref(), line, byte);
        loop {
            let pass = al::forward(re, state.plan, state.pos, &skip, &mut |a, z| self.stretch(a, z));
            let stretch = &pass.stretch;
            for &(s, e) in &pass.found {
                let (first, _) = stretch.position(s);
                let (last, byte) = stretch.position(e);
                if state.open.as_ref().is_some_and(|region| first > region.last) {
                    close_region(state, stretch, held);
                }
                let with = re.captures_at(&stretch.text, s).map(|caps| expansion(&caps, options)).unwrap_or_default();
                let eol = self.break_eol(first);
                let region = state.open.get_or_insert_with(|| Region { first, last: first, out: al::Out::default(), copied: (first, 0) });
                region.out.copy(stretch, stretch.offset(region.copied.0, region.copied.1), s);
                region.out.put(&with, eol);
                region.copied = (last, byte);
                region.last = region.last.max(last);
                *replaced += 1;
            }
            if *held > *most_held {
                *too_large = true;
                *replaced = 0;
                state.done = Vec::new();
                return None;
            }
            match pass.next {
                Some(next) => {
                    if state.open.as_ref().is_some_and(|region| region.last < next.0) {
                        close_region(state, stretch, held);
                    }
                    state.pos = next;
                }
                None => {
                    close_region(state, stretch, held);
                    break;
                }
            }
            if began.elapsed() >= budget {
                return Some(state.pos.0 as f32 / count as f32);
            }
        }
        let regions = std::mem::take(&mut state.done);
        if *replaced > 0 {
            self.push_undo(None);
            self.put_regions(regions);
            self.snap_caret();
            self.collapse_to_caret();
            self.edited();
        }
        None
    }

    /// Replace for one line, where what's put in has a line break, so the line becomes more than one.
    pub(super) fn put_replacement_in_line(&mut self, line: usize, from: usize, to: usize, with: &str) {
        let stretch = self.stretch(line, line + 1);
        self.put_replacement(&stretch, stretch.offset(line, from), stretch.offset(line, to), with);
    }

    /// Puts the lines made from lines a Replace All split in two or more.
    pub(super) fn put_splits(&mut self, splits: Vec<(usize, Vec<(Arc<str>, Eol)>)>) {
        for (line, rest) in splits.into_iter().rev() {
            let rows: Vec<Arc<str>> = rest.iter().map(|(text, _)| text.clone()).collect();
            self.lines.replace_range(line + 1, line + 1, rows);
            for (k, (_, eol)) in rest.iter().enumerate() {
                if line + k + 2 < self.lines.len() && *eol != Eol::None {
                    self.lines.set_terminator(line + 1 + k, *eol);
                }
            }
        }
    }

    /// The ending a line break put in at this line has, for Replace All.
    pub(super) fn break_eol_of(&self, line: usize) -> Eol {
        self.break_eol(line)
    }
}

/// Finishes the lines being made, with the rest of the last old line one of them touched.
fn close_region(state: &mut ReplaceAll, stretch: &al::Stretch, held: &mut usize) {
    let Some(mut region) = state.open.take() else {
        return;
    };
    let from = stretch.offset(region.copied.0, region.copied.1);
    region.out.copy(stretch, from, stretch.starts[(region.last - stretch.first + 1).min(stretch.lines())]);
    let lines = region.out.finish();
    *held += lines.iter().map(|(text, _)| text.len() + 16).sum::<usize>();
    state.done.push((region.first, region.last + 1, lines));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::TextFormat;
    use std::path::Path;

    /// A buffer holding a file's bytes, with the line endings they have.
    fn file(text: &str) -> TextBuffer {
        let mut format = TextFormat::default();
        let decoded = crate::codec::decode(text.as_bytes(), &mut format);
        let mut b = TextBuffer { format, ..TextBuffer::default() };
        b.set_decoded(decoded);
        b
    }

    /// The bytes the buffer would save.
    fn saved(b: &TextBuffer) -> String {
        String::from_utf8(b.encode(&b.format, crate::codec::Lossy::Refuse).unwrap()).unwrap()
    }

    fn regex(pattern: &str) -> SearchOptions {
        SearchOptions { pattern: pattern.into(), regex: true, ..SearchOptions::default() }
    }

    fn replacing(pattern: &str, replacement: &str) -> SearchOptions {
        SearchOptions { replacement: replacement.into(), ..regex(pattern) }
    }

    fn ultra(pattern: &str, replacement: &str) -> SearchOptions {
        SearchOptions { syntax: crate::regex_syntax::Syntax::UltraEdit, ..replacing(pattern, replacement) }
    }

    #[test]
    fn a_pattern_that_cant_match_a_line_break_is_searched_a_line_at_a_time() {
        for pattern in ["a.b", "[^x]+", r"\S+", "^b", "a$"] {
            assert!(!crate::across_lines::is_across(&TextBuffer::build_regex(&regex(pattern)).unwrap()), "{pattern}");
        }
        for pattern in [r"\n", r"a\r\nb", r"\s+", "a[\\n]"] {
            assert!(crate::across_lines::is_across(&TextBuffer::build_regex(&regex(pattern)).unwrap()), "{pattern}");
        }
        let mut b = file("a\nb\n");
        // [^x]+ stays on its line, as it always has.
        assert_eq!(b.find(&regex("[^x]+")), Ok(true));
        assert_eq!(b.selection_text(), "a");
    }

    #[test]
    fn n_finds_a_line_end_in_a_unix_file_and_a_windows_one() {
        for text in ["one\ntwo\nthree", "one\r\ntwo\r\nthree", "one\rtwo\rthree"] {
            let mut b = file(text);
            let nl = if text.contains("\r\n") { "\r\n" } else if text.contains('\r') { "\r" } else { "\n" };
            if nl != "\r" {
                assert_eq!(b.find(&regex(r"e\nt")), Ok(true), "{text:?}");
                assert_eq!((b.anchor_line, b.anchor_col, b.caret_line, b.caret_col), (0, 2, 1, 1));
            }
            let mut b = file(text);
            assert_eq!(b.find(&ultra("e^pt", "")), Ok(true), "{text:?}");
            assert_eq!((b.anchor_line, b.anchor_col, b.caret_line, b.caret_col), (0, 2, 1, 1));
            let _ = nl;
        }
    }

    #[test]
    fn crlf_in_the_pattern_matches_a_windows_file_only() {
        let mut windows = file("one\r\ntwo");
        assert_eq!(windows.find(&regex(r"one\r\ntwo")), Ok(true));
        assert_eq!(windows.selection_text(), "one\r\ntwo");
        let mut unix = file("one\ntwo");
        assert_eq!(unix.find(&regex(r"one\r\ntwo")), Ok(false));
        assert_eq!(unix.find(&regex(r"one\ntwo")), Ok(true));
    }

    #[test]
    fn a_blank_line_between_braces() {
        let mut b = file("fn a() {\n}\n\n{\nx\n}\n");
        assert_eq!(b.find(&regex(r"\}\n\n\{")), Ok(true));
        assert_eq!((b.anchor_line, b.anchor_col, b.caret_line, b.caret_col), (1, 0, 3, 1));
        let mut windows = file("}\r\n\r\n{");
        assert_eq!(windows.find(&regex(r"\}\n\n\{")), Ok(true), "\\n matches the CRLF, as in VS Code");
        assert_eq!(windows.selection_text(), "}\r\n\r\n{");
    }

    #[test]
    fn plain_text_with_a_line_break_in_it_is_found_whatever_the_file_has() {
        let literal = SearchOptions { pattern: "x.y\r\nz".into(), ..SearchOptions::default() };
        for text in ["a x.y\nz b", "a x.y\r\nz b", "a x.y\rz b"] {
            let mut b = file(text);
            assert_eq!(b.find(&literal), Ok(true), "{text:?}");
            assert_eq!((b.anchor_line, b.anchor_col, b.caret_line, b.caret_col), (0, 2, 1, 1), "{text:?}");
        }
        assert_eq!(file("axy\nz").find(&literal), Ok(false), "the dot is only a dot");
    }

    #[test]
    fn find_next_and_previous_go_round_the_file() {
        let mut b = file("a\nb\n..\na\nb\n");
        let o = regex(r"a\nb");
        assert_eq!(b.find(&o), Ok(true));
        assert_eq!((b.anchor_line, b.caret_line), (0, 1));
        assert_eq!(b.find(&o), Ok(true));
        assert_eq!((b.anchor_line, b.caret_line), (3, 4));
        assert_eq!(b.find(&o), Ok(true), "round to the first again");
        assert_eq!(b.anchor_line, 0);
        let back = SearchOptions { backward: true, ..o.clone() };
        assert_eq!(b.find(&back), Ok(true), "backward from the first goes round to the last");
        assert_eq!(b.anchor_line, 3);
        assert_eq!(b.find(&back), Ok(true));
        assert_eq!(b.anchor_line, 0);
        assert_eq!(file("a\n").find(&o), Ok(false));
    }

    #[test]
    fn replace_all_can_join_lines_and_it_undoes_in_one_step() {
        for (text, eol) in [("one\ntwo\nthree\n", "\n"), ("one\r\ntwo\r\nthree\r\n", "\r\n")] {
            let mut b = file(text);
            assert_eq!(b.replace_all(&replacing(r"\n", " ")), Ok(3), "every line end, the last one too, which leaves an empty last line");
            let _ = eol;
            b.undo();
            assert_eq!(saved(&b), text, "one Undo brings every line back");
        }
        let mut b = file("one\r\ntwo\r\nthree");
        assert_eq!(b.replace_all(&replacing(r"\r\n", ", ")), Ok(2));
        assert_eq!(saved(&b), "one, two, three");
        b.undo();
        assert_eq!(saved(&b), "one\r\ntwo\r\nthree");
        b.redo();
        assert_eq!(saved(&b), "one, two, three");
    }

    #[test]
    fn replace_all_can_split_lines_with_the_files_own_line_end() {
        let mut windows = file("a,b,c\r\nd\r\n");
        assert_eq!(windows.replace_all(&replacing(",", r"\n")), Ok(2), "the pattern can't match a line break, so it's a line at a time");
        assert_eq!(saved(&windows), "a\r\nb\r\nc\r\nd\r\n");
        windows.undo();
        assert_eq!(saved(&windows), "a,b,c\r\nd\r\n");
        let mut unix = file("a,b\nc,d");
        assert_eq!(unix.replace_all(&ultra(",", "^p")), Ok(2));
        assert_eq!(saved(&unix), "a\nb\nc\nd");
        let mut old_mac = file("a,b\rc");
        assert_eq!(old_mac.replace_all(&replacing(",", r"\n")), Ok(1));
        assert_eq!(saved(&old_mac), "a\rb\rc");
    }

    #[test]
    fn a_match_across_lines_can_be_replaced_by_more_or_fewer_lines() {
        // Two lines become three.
        let mut b = file("one\r\ntwo\r\nend");
        assert_eq!(b.replace_all(&replacing(r"e\r\nt", r"E\nX\nT")), Ok(1));
        assert_eq!(saved(&b), "onE\r\nX\r\nTwo\r\nend");
        // Groups carry across the join.
        let mut b = file("key:\nvalue\nkey2:\nvalue2\n");
        assert_eq!(b.replace_all(&replacing(r"(\w+):\n(\w+)", "$1=$2")), Ok(2));
        assert_eq!(saved(&b), "key=value\nkey2=value2\n");
        // A blank line is taken out, and two matches touching the same line are both done.
        let mut b = file("a\n\n\nb\n\n\nc");
        assert_eq!(b.replace_all(&replacing(r"\n\n+", "\n")), Ok(2));
        assert_eq!(saved(&b), "a\nb\nc");
        let mut b = file("a\nb\nc\nd");
        assert_eq!(b.replace_all(&replacing(r"\n", "-")), Ok(3));
        assert_eq!(saved(&b), "a-b-c-d");
        assert_eq!(b.line_count(), 1);
    }

    #[test]
    fn replace_does_one_match_then_finds_the_next() {
        let mut b = file("a\nb\nx\na\nb\n");
        let o = replacing(r"a\nb", "AB");
        assert_eq!(b.find(&o), Ok(true));
        assert_eq!(b.replace_current(&o), Ok(true));
        assert_eq!(saved(&b), "AB\nx\na\nb\n");
        assert_eq!((b.anchor_line, b.caret_line), (2, 3), "the next match is selected");
        assert_eq!(b.replace_current(&o), Ok(false), "there's no next match left to select");
        assert_eq!(saved(&b), "AB\nx\nAB\n");
        b.undo();
        assert_eq!(saved(&b), "AB\nx\na\nb\n");
        // A line break in what goes in splits the line, with the caret after it.
        let mut b = file("a,b\r\nc");
        let split = replacing(",", r"\n");
        assert_eq!(b.find(&split), Ok(true));
        b.replace_current(&split).unwrap();
        assert_eq!(saved(&b), "a\r\nb\r\nc");
    }

    #[test]
    fn a_match_across_the_join_of_two_stretches_is_found() {
        // The pattern's longest match is 3 bytes, so a stretch answers for 2000 lines and reaches 4 on.
        let mut lines: Vec<String> = (0..6000).map(|n| format!("line {n}")).collect();
        lines[1999] = "p".into();
        lines[2000] = "q".into();
        lines[3999] = "p".into();
        lines[4000] = "q".into();
        let text = lines.join("\n");
        let mut b = file(&text);
        let o = regex(r"p\nq");
        assert_eq!(b.find(&o), Ok(true));
        assert_eq!((b.anchor_line, b.caret_line), (1999, 2000));
        assert_eq!(b.find(&o), Ok(true));
        assert_eq!((b.anchor_line, b.caret_line), (3999, 4000));
        let back = SearchOptions { backward: true, ..o.clone() };
        assert_eq!(b.find(&back), Ok(true));
        assert_eq!((b.anchor_line, b.caret_line), (1999, 2000));
        assert_eq!(b.replace_all(&replacing(r"p\nq", "pq")), Ok(2));
        assert_eq!(b.line_count(), 5998);
        assert_eq!(&*b.line(1999), "pq");
        assert_eq!(&*b.line(3998), "pq");
    }

    #[test]
    fn stretches_find_what_the_whole_text_does_wherever_they_join() {
        use crate::across_lines::{Plan, Stretch, forward};
        let lines: Vec<String> = (0..60).map(|n| if n % 7 == 3 || n % 7 == 4 { "ab".into() } else { "-".into() }).collect();
        let re = regex::Regex::new(&format!("{}{}", crate::across_lines::MARK, crate::across_lines::prepare(r"b\na"))).unwrap();
        let get = |first: usize, last: usize| {
            let last = last.min(lines.len());
            let mut s = Stretch::new(first, last >= lines.len());
            for i in first..last {
                s.push(&lines[i], if i + 1 == lines.len() { crate::codec::Eol::None } else { crate::codec::Eol::Lf });
            }
            s
        };
        let whole: Vec<(usize, usize)> = {
            let s = get(0, 60);
            re.find_iter(&s.text).map(|m| (s.position(m.start()).0, s.position(m.end()).0)).collect()
        };
        assert_eq!(whole.len(), 8);
        for width in 1..9 {
            let plan = Plan { width, overlap: 3, unbounded: false };
            let mut pos = (0, 0);
            let mut found = Vec::new();
            loop {
                let pass = forward(&re, plan, pos, &|_, _| false, &mut |a, z| get(a, z));
                found.extend(pass.found.iter().map(|&(s, e)| (pass.stretch.position(s).0, pass.stretch.position(e).0)));
                match pass.next {
                    Some(next) => pos = next,
                    None => break,
                }
            }
            assert_eq!(found, whole, "width {width}");
        }
    }

    #[test]
    fn code_only_skips_matches_in_comments() {
        let marks = crate::tools::comment_marks("C");
        let mut b = file("// a\nb\nx = 1; /* a\nb */\nz = a\nb;\n");
        let o = SearchOptions { code_only: marks, ..regex(r"a\nb") };
        assert_eq!(b.find(&o), Ok(true));
        assert_eq!(b.anchor_line, 4);
        assert_eq!(b.replace_all(&SearchOptions { replacement: "C".into(), ..o }), Ok(1));
        assert_eq!(saved(&b), "// a\nb\nx = 1; /* a\nb */\nz = C;\n");
    }

    #[test]
    fn find_in_files_shows_a_match_at_its_first_line_with_the_lines_it_covers() {
        use crate::find_files::{SearchJob, search_lines_ended};
        let re = TextBuffer::build_regex(&regex(r"b\r\nc")).unwrap();
        let job = SearchJob::default();
        let lines = ["a", "b", "c", "d"];
        search_lines_ended(Path::new("f"), &lines, &|_| crate::codec::Eol::CrLf, &re, &job);
        let hits = job.hits.lock().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].line, hits[0].start, hits[0].end, hits[0].ends_at), (1, 0, 1, Some((2, 1))));
        assert_eq!(hits[0].text, "b");
        drop(hits);
        let lf = SearchJob::default();
        search_lines_ended(Path::new("f"), &lines, &|_| crate::codec::Eol::Lf, &re, &lf);
        assert!(lf.hits.lock().unwrap().is_empty(), "\\r\\n isn't in a Unix file");
    }

    #[test]
    fn find_in_files_reads_files_and_big_files_across_lines() {
        use crate::find_files::{SearchJob, search_file};
        let dir = std::env::temp_dir().join(format!("limoniter-across-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("w.txt"), "one\r\ntwo\r\nthree\r\n").unwrap();
        let re = TextBuffer::build_regex(&regex(r"one\r\ntwo")).unwrap();
        let job = SearchJob::default();
        search_file(&dir.join("w.txt"), &re, &job);
        let hits = job.hits.lock().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].line, hits[0].ends_at), (0, Some((1, 3))));
        drop(hits);
        let _ = std::fs::remove_dir_all(&dir);
        // The streaming reader, with a match each side of the join of two stretches.
        let mut text = String::new();
        for n in 0..5000 {
            text.push_str(match n {
                1999 | 3999 => "p\r\n",
                2000 | 4000 => "q\r\n",
                _ => "x\r\n",
            });
        }
        let re = TextBuffer::build_regex(&regex(r"p\nq")).unwrap();
        let job = SearchJob::default();
        crate::find_files::search_big_file_for_test(std::io::Cursor::new(text.into_bytes()), &re, &job);
        let lines: Vec<usize> = job.hits.lock().unwrap().iter().map(|hit| hit.line).collect();
        assert_eq!(lines, [1999, 3999]);
    }

    #[test]
    fn replace_in_files_joins_lines_and_keeps_the_file_encoding() {
        let dir = std::env::temp_dir().join(format!("limoniter-across-r-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("w.txt");
        std::fs::write(&path, "a\r\nb\r\nc\r\n").unwrap();
        let (count, _) = crate::find_files::replace_in_file(&path, &replacing(r"a\r\nb", "ab\\n"), false).unwrap();
        assert_eq!(count, 1);
        assert_eq!(std::fs::read(&path).unwrap(), b"ab\r\n\r\nc\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A big file's text, as the editor would change it, for comparing the streamed replace with.
    fn changed_in_the_editor(text: &str, o: &SearchOptions) -> (usize, String) {
        let mut b = file(text);
        let count = b.replace_all(o).unwrap();
        (count, saved(&b))
    }

    #[test]
    fn a_huge_file_is_replaced_across_lines_as_the_editor_would_and_progress_is_told() {
        let dir = std::env::temp_dir().join(format!("limoniter-across-huge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 45,000 Windows lines with a pair to join at each place a stretch is cut (every 2000 lines, and every 10,000).
        let mut text = String::new();
        for n in 0..45_000 {
            text.push_str(match n % 1999 {
                0 => "p\r\n",
                1 => "q\r\n",
                _ => "x\r\n",
            });
        }
        text.push_str("end");
        let path = dir.join("huge.txt");
        std::fs::write(&path, &text).unwrap();
        for (pattern, replacement) in [("p\\nq", "pq"), ("p\\nq", "p\\n\\nq"), (r"p\s+q", "P-Q"), (r"(p)\r\n(q)", "$2\\n$1")] {
            let options = replacing(pattern, replacement);
            let (expected_count, expected) = changed_in_the_editor(&text, &options);
            assert!(expected_count > 20, "{pattern}");
            let job = crate::find_files::ReplaceJob::default();
            let (count, _) = crate::find_files::replace_in_big_file(&path, &options, false, Some(&job)).unwrap();
            assert_eq!(count, expected_count, "{pattern}");
            assert_eq!(String::from_utf8(std::fs::read(&path).unwrap()).unwrap(), expected, "{pattern}");
            assert_eq!(job.file_total.load(std::sync::atomic::Ordering::Relaxed), text.len() as u64);
            assert_eq!(job.file_done.load(std::sync::atomic::Ordering::Relaxed), text.len() as u64, "all of it was read");
            std::fs::write(&path, &text).unwrap();
        }
        // A file with Unix line ends, a byte order mark and a replacement with a break keeps all three.
        std::fs::write(&path, b"\xEF\xBB\xBFone\ntwo\nthree\n").unwrap();
        let (count, _) = crate::find_files::replace_in_big_file(&path, &replacing(r"one\ntwo", "1,\\n2"), false, None).unwrap();
        assert_eq!(count, 1);
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBF1,\n2\nthree\n");
        // Bytes that aren't UTF-8 are refused, and the file is left alone.
        std::fs::write(&path, b"one\ntwo \xE9\nthree\n").unwrap();
        assert!(crate::find_files::replace_in_big_file(&path, &replacing(r"one\ntwo", "x"), false, None).unwrap_err().contains("UTF-8"));
        assert_eq!(std::fs::read(&path).unwrap(), b"one\ntwo \xE9\nthree\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_match_with_no_end_to_it_is_capped_at_10000_lines_and_says_so() {
        let dir = std::env::temp_dir().join(format!("limoniter-across-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = String::from("BEGIN\n");
        for _ in 0..40_000 {
            text.push_str("filler\nEND\n");
        }
        let path = dir.join("long.txt");
        std::fs::write(&path, &text).unwrap();
        // Greedy, it would run to the last END in the file; the most that can be followed is 10,000 lines.
        let options = replacing(r"(?s)BEGIN.*END", "cut");
        let problem = crate::find_files::replace_in_big_file(&path, &options, false, None).unwrap_err();
        assert!(problem.contains("10000 lines"), "{problem}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "left as it was");
        // Finding says so too.
        let re = TextBuffer::build_regex(&options).unwrap();
        let job = crate::find_files::SearchJob::default();
        crate::find_files::search_big_file_for_test(std::io::Cursor::new(text.clone().into_bytes()), &re, &job);
        assert!(job.capped.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!job.hits.lock().unwrap().is_empty());
        // A pattern that stays short isn't capped, in the same file.
        let short = TextBuffer::build_regex(&regex(r"BEGIN\nfiller")).unwrap();
        let job = crate::find_files::SearchJob::default();
        crate::find_files::search_big_file_for_test(std::io::Cursor::new(text.into_bytes()), &short, &job);
        assert!(!job.capped.load(std::sync::atomic::Ordering::Relaxed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_break_typed_or_pasted_into_a_regular_expression_finds_any_kind() {
        for text in ["one\ntwo\nthree", "one\r\ntwo\r\nthree"] {
            let mut b = file(text);
            assert!(b.find(&regex("one\ntwo")).unwrap(), "{text:?}");
            assert_eq!((b.anchor_line, b.caret_line), (0, 1), "{text:?}");
            // Pasted from Windows, it has both characters.
            let mut b = file(text);
            assert!(b.find(&regex("one\r\ntwo")).unwrap(), "{text:?}");
        }
    }
}

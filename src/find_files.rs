//! Find in Files: searches a folder on a background thread, so the window stays responsive.

use crate::across_lines as across;
use crate::codec::{self, Eol, TextFormat};
use crate::text_buffer::{SearchOptions, TextBuffer};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Stops at this many results, because more can't usefully be read.
pub const MAX_HITS: usize = 10_000;
const MAX_SHOWN_LINE_CHARS: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
    /// For a match that runs on to later lines: the line it ends on and the byte it ends at there. Then `end` is only the
    /// end of its first line, which is the line it's shown at.
    pub ends_at: Option<(usize, usize)>,
}

#[derive(Default)]
pub struct SearchJob {
    pub hits: Mutex<Vec<Hit>>,
    pub files_searched: AtomicUsize,
    pub files_unreadable: AtomicUsize,
    pub finished: AtomicBool,
    pub cancel: AtomicBool,
    pub truncated: AtomicBool,
    /// A match that has no longest length ran to the most lines (10,000) a huge file's search can follow, so it may have
    /// been cut short.
    pub capped: AtomicBool,
}

/// Matches a name against patterns like "*.rs;*.txt"; an empty list matches everything.
pub fn name_matches(name: &str, patterns: &str) -> bool {
    let name = name.to_lowercase();
    let mut any = false;
    for pattern in patterns.split([';', ',']).map(str::trim).filter(|p| !p.is_empty()) {
        any = true;
        if wildcard(&pattern.to_lowercase(), &name) {
            return true;
        }
    }
    !any
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            back = Some((pi, ni));
            pi += 1;
        } else if let Some((star, matched)) = back {
            pi = star + 1;
            ni = matched + 1;
            back = Some((star, matched + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// Starts searching a folder; the job fills in as files are read.
pub fn start(folder: PathBuf, patterns: String, recursive: bool, options: &SearchOptions) -> Result<Arc<SearchJob>, String> {
    let re = TextBuffer::build_regex(options)?;
    let job = Arc::new(SearchJob::default());
    let worker = job.clone();
    std::thread::spawn(move || {
        // If this fails, the search ends rather than appearing to run for ever.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| walk(&folder, &patterns, recursive, &re, &worker)));
        worker.finished.store(true, Ordering::SeqCst);
    });
    Ok(job)
}

/// Starts searching a list of files, such as the favorites.
pub fn start_list(files: Vec<PathBuf>, options: &SearchOptions) -> Result<Arc<SearchJob>, String> {
    let re = TextBuffer::build_regex(options)?;
    let job = Arc::new(SearchJob::default());
    let worker = job.clone();
    std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for path in &files {
                if worker.cancel.load(Ordering::Relaxed) || worker.truncated.load(Ordering::Relaxed) {
                    break;
                }
                search_file(path, &re, &worker);
            }
        }));
        worker.finished.store(true, Ordering::SeqCst);
    });
    Ok(job)
}

fn walk(folder: &Path, patterns: &str, recursive: bool, re: &Regex, job: &SearchJob) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        job.files_unreadable.fetch_add(1, Ordering::Relaxed);
        return;
    };
    for entry in entries.flatten() {
        if job.cancel.load(Ordering::Relaxed) || job.truncated.load(Ordering::Relaxed) {
            return;
        }
        // Links are not followed, so a link back up the tree can't make the search go round forever.
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            if recursive {
                walk(&path, patterns, recursive, re, job);
            }
        } else if kind.is_file() && name_matches(&entry.file_name().to_string_lossy(), patterns) {
            search_file(&path, re, job);
        }
    }
}

/// Files bigger than this are searched a line at a time, rather than read in whole.
const STREAM_ABOVE: u64 = 16 * 1024 * 1024;

/// Searches a big file as it is read, however large it is.
fn search_big_file(path: &Path, re: &Regex, job: &SearchJob) -> std::io::Result<()> {
    use std::io::BufRead;
    let mut reader = std::io::BufReader::with_capacity(1024 * 1024, std::fs::File::open(path)?);
    if across::is_across(re) {
        return search_big_file_across(&mut reader, path, re, job);
    }
    let mut line = Vec::new();
    let mut number = 0usize;
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if number == 0 && codec::looks_binary(&line) {
            return Ok(());
        }
        if job.cancel.load(Ordering::Relaxed) || job.truncated.load(Ordering::Relaxed) {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&line);
        let body = text.trim_end_matches(['\r', '\n']);
        if re.is_match(body) {
            let mut found = Vec::new();
            for m in re.find_iter(body).filter(|m| !m.is_empty()) {
                found.push(Hit { path: path.to_path_buf(), line: number, start: m.start(), end: m.end(), text: body.chars().take(MAX_SHOWN_LINE_CHARS).collect(), ends_at: None });
            }
            add_hits(found, job);
        }
        number += 1;
    }
}

/// Lines read from a file a stretch at a time, for a pattern that can match a line break. Only the lines still wanted are held.
struct Reader<R: std::io::BufRead> {
    reader: R,
    lines: std::collections::VecDeque<(String, Eol)>,
    /// The number of the first line held.
    base: usize,
    finished: bool,
    failed: Option<std::io::Error>,
    /// Bytes that aren't UTF-8 stop the reading with an error, instead of being turned into replacement characters. A
    /// replace must not change what it doesn't mean to.
    strict: bool,
    /// How many bytes have been read so far, for progress.
    bytes: u64,
}

impl<R: std::io::BufRead> Reader<R> {
    fn new(reader: R, strict: bool) -> Self {
        Reader { reader, lines: Default::default(), base: 0, finished: false, failed: None, strict, bytes: 0 }
    }

    fn push_line(&mut self, body: &[u8], eol: Eol) {
        let text = if self.strict {
            match std::str::from_utf8(body) {
                Ok(text) => text.to_string(),
                Err(_) => {
                    self.failed = Some(std::io::Error::new(std::io::ErrorKind::InvalidData, "not UTF-8"));
                    self.finished = true;
                    return;
                }
            }
        } else {
            String::from_utf8_lossy(body).into_owned()
        };
        self.lines.push_back((text, eol));
    }

    /// The lines from the first to before the second, as a stretch.
    fn stretch(&mut self, first: usize, last: usize) -> across::Stretch {
        while self.base < first && !self.lines.is_empty() {
            self.lines.pop_front();
            self.base += 1;
        }
        let mut raw = Vec::new();
        while !self.finished && self.base + self.lines.len() < last {
            raw.clear();
            match self.reader.read_until(b'\n', &mut raw) {
                Ok(0) => self.finished = true,
                Ok(read) => {
                    self.bytes += read as u64;
                    // A lone carriage return ends a line too, as it does when the file's opened.
                    let mut rest = raw.as_slice();
                    while let Some(at) = memchr::memchr2(b'\n', b'\r', rest) {
                        let (size, eol) = match (rest[at], rest.get(at + 1)) {
                            (b'\r', Some(b'\n')) => (2, Eol::CrLf),
                            (b'\r', _) => (1, Eol::Cr),
                            _ => (1, Eol::Lf),
                        };
                        self.push_line(&rest[..at], eol);
                        rest = &rest[at + size..];
                    }
                    if !rest.is_empty() {
                        self.push_line(rest, Eol::None);
                    }
                }
                Err(e) => {
                    self.failed = Some(e);
                    self.finished = true;
                }
            }
        }
        let end = (self.base + self.lines.len()).min(last);
        let mut stretch = across::Stretch::new(first, self.finished && end == self.base + self.lines.len());
        for i in first..end {
            let (body, eol) = &self.lines[i - self.base];
            stretch.push(body, *eol);
        }
        stretch
    }
}

/// Searches a big file as it is read, for a pattern that can match a line break.
fn search_big_file_across(reader: impl std::io::BufRead, path: &Path, re: &Regex, job: &SearchJob) -> std::io::Result<()> {
    let mut source = Reader::new(reader, false);
    let first = source.stretch(0, 1);
    if first.lines() > 0 && codec::looks_binary(first.line_text(0).as_bytes()) {
        return Ok(());
    }
    let plan = across::Plan::for_regex(re, usize::MAX, true);
    let mut pos = (0, 0);
    loop {
        if job.cancel.load(Ordering::Relaxed) || job.truncated.load(Ordering::Relaxed) {
            return Ok(());
        }
        let pass = across::forward(re, plan, pos, &|_, _| false, &mut |a, z| source.stretch(a, z));
        if pass.capped {
            job.capped.store(true, Ordering::Relaxed);
        }
        add_hits(pass.found.iter().map(|&(s, e)| hit_across(path, &pass.stretch, s, e)).collect(), job);
        match pass.next {
            Some(next) => pos = next,
            None => break,
        }
    }
    source.failed.map_or(Ok(()), Err)
}

/// For the tests: searches a stream as a big file is.
#[cfg(test)]
pub(crate) fn search_big_file_for_test(reader: impl std::io::BufRead, re: &Regex, job: &SearchJob) {
    search_big_file_across(reader, Path::new("stream"), re, job).unwrap();
}

/// A match found in a stretch, shown at its first line.
fn hit_across(path: &Path, stretch: &across::Stretch, start: usize, end: usize) -> Hit {
    let (line, from) = stretch.position(start);
    let (last, to) = stretch.position(end);
    let text = stretch.line_text(line);
    let same = last == line;
    Hit { path: path.to_path_buf(), line, start: from, end: if same { to } else { text.len() }, text: text.chars().take(MAX_SHOWN_LINE_CHARS).collect(), ends_at: (!same).then_some((last, to)) }
}

/// Searches one file on disk.
pub fn search_file(path: &Path, re: &Regex, job: &SearchJob) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > STREAM_ABOVE) {
        job.files_searched.fetch_add(1, Ordering::Relaxed);
        if search_big_file(path, re, job).is_err() {
            job.files_unreadable.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    let bytes = std::fs::read(path).ok();
    let Some(bytes) = bytes else {
        job.files_unreadable.fetch_add(1, Ordering::Relaxed);
        return;
    };
    job.files_searched.fetch_add(1, Ordering::Relaxed);
    if codec::looks_binary(&bytes) {
        return;
    }
    let found = codec::detect(&bytes);
    let mut format = TextFormat { charset: found.charset, ..TextFormat::default() };
    let decoded = codec::decode(&bytes, &mut format);
    let (base, exceptions) = (decoded.base, decoded.exceptions);
    search_lines_ended(path, &decoded.lines, &|i| exceptions.get(&i).copied().unwrap_or(base), re, job);
}

/// Adds every match in some lines to the job's results. The lines' endings are known, so a pattern that can match a
/// line break is looked for across them.
pub fn search_lines_ended<S: AsRef<str>>(path: &Path, lines: &[S], eol_of: &dyn Fn(usize) -> Eol, re: &Regex, job: &SearchJob) {
    if across::is_across(re) {
        let (count, plan) = (lines.len(), across::Plan::for_regex(re, lines.len(), false));
        let mut get = |first: usize, last: usize| {
            let last = last.min(count);
            let mut stretch = across::Stretch::new(first, last >= count);
            for (i, line) in lines[first..last].iter().enumerate().map(|(k, line)| (first + k, line)) {
                stretch.push(line.as_ref(), if i + 1 == count { Eol::None } else { eol_of(i) });
            }
            stretch
        };
        let mut pos = (0, 0);
        loop {
            if job.cancel.load(Ordering::Relaxed) || job.truncated.load(Ordering::Relaxed) {
                return;
            }
            let pass = across::forward(re, plan, pos, &|_, _| false, &mut get);
            if pass.capped {
                job.capped.store(true, Ordering::Relaxed);
            }
            add_hits(pass.found.iter().map(|&(s, e)| hit_across(path, &pass.stretch, s, e)).collect(), job);
            match pass.next {
                Some(next) => pos = next,
                None => return,
            }
        }
    }
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let line = line.as_ref();
        for m in re.find_iter(line).filter(|m| !m.is_empty()) {
            found.push(Hit {
                path: path.to_path_buf(),
                line: i,
                start: m.start(),
                end: m.end(),
                text: line.chars().take(MAX_SHOWN_LINE_CHARS).collect(),
                ends_at: None,
            });
        }
    }
    add_hits(found, job);
}

fn add_hits(mut found: Vec<Hit>, job: &SearchJob) {
    if found.is_empty() {
        return;
    }
    let mut hits = job.hits.lock().unwrap();
    let room = MAX_HITS.saturating_sub(hits.len());
    if found.len() > room {
        found.truncate(room);
        job.truncated.store(true, Ordering::Relaxed);
    }
    hits.extend(found);
}

/// The most Replace in Files will read in to change. It has to hold the whole file twice over for a moment.
const MOST_REPLACED_BYTES: u64 = 256 * 1024 * 1024;

/// How a Replace in Files came out.
#[derive(Default)]
pub struct ReplaceReport {
    pub files_changed: usize,
    pub open_files_changed: usize,
    pub replaced: usize,
    pub backups: usize,
    /// Files left as they were, and why.
    pub skipped: Vec<(PathBuf, String)>,
}

#[derive(Default)]
pub struct ReplaceJob {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub finished: AtomicBool,
    pub report: Mutex<ReplaceReport>,
    /// How far through the file being changed it has got, in bytes, when that file is a huge one (otherwise both are 0).
    pub file_done: AtomicU64,
    pub file_total: AtomicU64,
}

/// A name for a backup that isn't already in use, so that an earlier backup is never overwritten.
pub(crate) fn free_backup_name(path: &Path) -> PathBuf {
    let with = |tail: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(tail);
        PathBuf::from(name)
    };
    let first = with(".bak");
    if !first.exists() {
        return first;
    }
    (2..10_000).map(|number| with(&format!(".bak{number}"))).find(|name| !name.exists()).unwrap_or(first)
}

/// Writes a line that had matches, in the file's own encoding. Lines without any are copied exactly as they were.
fn write_replaced(out: &mut impl std::io::Write, re: &Regex, options: &SearchOptions, format: &TextFormat, set: &'static crate::charset::Charset, body: &[u8], eol: &[u8], count: &mut usize) -> Result<(), String> {
    let text = codec::decode_line(body, set);
    match crate::text_buffer::replaced_line(re, options, &text) {
        Some((replaced, here)) => {
            // A line break in the replacement is the line's own kind.
            let replaced = if replaced.contains(['\n', '\r']) { across::split_breaks(&replaced).join(if eol.is_empty() { "\n" } else { std::str::from_utf8(eol).unwrap_or("\n") }) } else { replaced };
            let bytes = codec::encode_with(&[replaced], &|_| codec::Eol::None, format, codec::Lossy::Refuse).map_err(|_| crate::i18n::tf!("{} can't hold the replacement text", format.encoding_name()))?;
            out.write_all(&bytes).map_err(|e| e.to_string())?;
            *count += here;
        }
        None => out.write_all(body).map_err(|e| e.to_string())?,
    }
    Ok(())
}

/// What Replace puts for a match: the replacement with its groups filled in.
fn expansion(caps: &regex::Captures, o: &SearchOptions) -> String {
    if o.regex {
        let mut out = String::new();
        caps.expand(&o.replacement_template(), &mut out);
        out
    } else {
        o.replacement.clone()
    }
}

/// Writes a huge file with a pattern that can match a line break replaced: a stretch of lines at a time, as the search does,
/// so only a stretch is held. Text between matches is written as it was. A line break in a replacement is the file's own,
/// as the line where the match starts has it. A match that may have been cut short by the 10,000-line limit stops it, so
/// the file is left as it was rather than changed wrongly.
fn write_across(mut reader: impl std::io::BufRead, out: &mut impl std::io::Write, re: &Regex, options: &SearchOptions, progress: Option<&ReplaceJob>) -> Result<usize, String> {
    // A byte order mark isn't part of the text; it goes back as it was.
    if reader.fill_buf().map_err(|e| e.to_string())?.starts_with(&[0xEF, 0xBB, 0xBF]) {
        reader.consume(3);
        out.write_all(&[0xEF, 0xBB, 0xBF]).map_err(|e| e.to_string())?;
    }
    let mut source = Reader::new(reader, true);
    let mut count = 0;
    let plan = across::Plan::for_regex(re, usize::MAX, true);
    let mut pos = (0, 0);
    let stopped = || -> String { crate::i18n::tr("it holds bytes that aren't UTF-8, which can't be changed across line ends at this size").to_string() };
    let mut first_pass = true;
    loop {
        let pass = across::forward(re, plan, pos, &|_, _| false, &mut |a, z| source.stretch(a, z));
        if source.failed.is_some() {
            return Err(source.failed.take().filter(|e| e.kind() != std::io::ErrorKind::InvalidData).map_or_else(stopped, |e| e.to_string()));
        }
        if pass.capped {
            return Err(crate::i18n::tf!("a match ran over more than {} lines, which is as far as a file this large can follow", across::MOST_LINES));
        }
        let stretch = &pass.stretch;
        if first_pass {
            first_pass = false;
            if stretch.lines() > 0 && codec::looks_binary(stretch.line_text(0).as_bytes()) {
                return Err(crate::i18n::tr("it looks like a binary file").to_string());
            }
        }
        let mut cursor = stretch.offset(pos.0, pos.1);
        for &(s, e) in &pass.found {
            let (line, byte) = stretch.position(e);
            if stretch.offset(line, byte) != e {
                return Err(crate::i18n::tr("a match ends between the two characters of a line end, which can't be changed at this size").to_string());
            }
            let (first, _) = stretch.position(s);
            let with = re.captures_at(&stretch.text, s).map(|caps| expansion(&caps, options)).unwrap_or_default();
            let eol = match stretch.eols[first - stretch.first] {
                Eol::None => "\n",
                other => across::break_text(other),
            };
            let with = if with.contains(['\n', '\r']) { across::split_breaks(&with).join(eol) } else { with };
            out.write_all(&stretch.text.as_bytes()[cursor..s]).map_err(|e| e.to_string())?;
            out.write_all(with.as_bytes()).map_err(|e| e.to_string())?;
            cursor = e;
            count += 1;
        }
        let upto = match pass.next {
            Some(next) => stretch.offset(next.0, next.1).max(cursor),
            None => stretch.text.len(),
        };
        out.write_all(&stretch.text.as_bytes()[cursor..upto]).map_err(|e| e.to_string())?;
        if let Some(job) = progress {
            job.file_done.store(source.bytes, Ordering::Relaxed);
        }
        match pass.next {
            Some(next) => pos = next,
            None => break,
        }
    }
    Ok(count)
}

/// Replaces in a file too big to read in, a line at a time, writing the result beside it as it goes. So it holds no
/// more than one line at a time, however big the file is. Every line without a match is copied byte for byte.
pub(crate) fn replace_in_big_file(path: &Path, options: &SearchOptions, backup: bool, progress: Option<&ReplaceJob>) -> Result<(usize, bool), String> {
    use std::io::{BufRead, Read, Write};
    let stamp = |meta: &std::fs::Metadata| (meta.len(), meta.modified().ok());
    let before = stamp(&std::fs::metadata(path).map_err(|e| e.to_string())?);
    let mut head = vec![0u8; 65536];
    let got = std::fs::File::open(path).and_then(|mut file| file.read(&mut head)).map_err(|e| e.to_string())?;
    head.truncate(got);
    if codec::looks_binary(&head) {
        return Err(crate::i18n::tr("it looks like a binary file").to_string());
    }
    let found = codec::detect(&head);
    if (found.charset.holds_characters() && found.charset.id != "utf-8") || found.charset.ebcdic {
        return Err(crate::i18n::tf!("it's in {}, which can't be changed a line at a time at this size", found.charset.name));
    }
    let format = TextFormat { charset: found.charset, ..TextFormat::default() };
    let by_bytes = format.charset.keep_bytes;
    let here = SearchOptions {
        pattern: if by_bytes { format.prepare_input(&options.pattern, format.state) } else { options.pattern.clone() },
        replacement: if by_bytes { format.prepare_input(&options.replacement, format.state) } else { options.replacement.clone() },
        whole_word: !by_bytes && options.whole_word,
        regex: !by_bytes && options.regex,
        ..options.clone()
    };
    let re = TextBuffer::build_regex(&here)?;
    let spans_lines = across::is_across(&re);
    if spans_lines && by_bytes {
        return Err(crate::i18n::tf!("it's in {}, which can't be changed across line ends at this size", format.charset.name));
    }
    let total = std::fs::metadata(path).map_or(0, |m| m.len());
    if let Some(job) = progress {
        job.file_total.store(total, Ordering::Relaxed);
        job.file_done.store(0, Ordering::Relaxed);
    }
    let mut temp_name = path.as_os_str().to_owned();
    temp_name.push(".limoniter-tmp");
    let temp = PathBuf::from(temp_name);
    let write_all = || -> Result<usize, String> {
        let mut reader = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path).map_err(|e| e.to_string())?);
        let file = std::fs::File::create(&temp).map_err(|e| e.to_string())?;
        let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
        if spans_lines {
            let count = write_across(&mut reader, &mut out, &re, &here, progress)?;
            out.flush().map_err(|e| e.to_string())?;
            out.get_ref().sync_all().map_err(|e| e.to_string())?;
            return Ok(count);
        }
        let mut read_so_far = 0u64;
        let mut line = Vec::new();
        let mut count = 0;
        let mut first = true;
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line).map_err(|e| e.to_string())? == 0 {
                break;
            }
            read_so_far += line.len() as u64;
            if let Some(job) = progress {
                job.file_done.store(read_so_far, Ordering::Relaxed);
            }
            let mut rest = line.as_slice();
            if first && rest.starts_with(&[0xEF, 0xBB, 0xBF]) {
                out.write_all(&rest[..3]).map_err(|e| e.to_string())?;
                rest = &rest[3..];
            }
            first = false;
            // A lone carriage return ends a line too, as it does when the file's opened.
            while let Some(at) = memchr::memchr2(b'\n', b'\r', rest) {
                let size = if rest[at] == b'\r' && rest.get(at + 1) == Some(&b'\n') { 2 } else { 1 };
                write_replaced(&mut out, &re, &here, &format, format.charset, &rest[..at], &rest[at..at + size], &mut count)?;
                out.write_all(&rest[at..at + size]).map_err(|e| e.to_string())?;
                rest = &rest[at + size..];
            }
            write_replaced(&mut out, &re, &here, &format, format.charset, rest, b"", &mut count)?;
        }
        out.flush().map_err(|e| e.to_string())?;
        out.get_ref().sync_all().map_err(|e| e.to_string())?;
        Ok(count)
    };
    let finished = write_all().and_then(|count| {
        if count == 0 {
            return Ok((0, false));
        }
        if stamp(&std::fs::metadata(path).map_err(|e| e.to_string())?) != before {
            return Err(crate::i18n::tr("another program changed it while it was being read").to_string());
        }
        if backup {
            std::fs::copy(path, free_backup_name(path)).map_err(|e| crate::i18n::tf!("its backup couldn't be written: {e}"))?;
        }
        std::fs::rename(&temp, path).map_err(|e| e.to_string())?;
        Ok((count, backup))
    });
    let _ = std::fs::remove_file(&temp);
    finished
}

/// Replaces every match in one file on disk, and says how many. Nothing's written unless something changed.
/// The file is read as it is now, and has to come back byte for byte before it's touched, so the only
/// differences in what's written are the replacements. The new file replaces the old only once it's safely written.
#[cfg(test)]
pub fn replace_in_file(path: &Path, options: &SearchOptions, backup: bool) -> Result<(usize, bool), String> {
    replace_in_file_with(path, options, backup, None)
}

/// As `replace_in_file`, telling a job how far a huge file has got.
fn replace_in_file_with(path: &Path, options: &SearchOptions, backup: bool, progress: Option<&ReplaceJob>) -> Result<(usize, bool), String> {
    if let Some(job) = progress {
        job.file_total.store(0, Ordering::Relaxed);
    }
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.permissions().readonly() {
        return Err(crate::i18n::tr("it's marked read-only").to_string());
    }
    if meta.len() > MOST_REPLACED_BYTES {
        return replace_in_big_file(path, options, backup, progress);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if codec::looks_binary(&bytes) {
        return Err(crate::i18n::tr("it looks like a binary file").to_string());
    }
    let found = codec::detect(&bytes);
    let mut format = TextFormat { charset: found.charset, has_bom: found.has_bom, certainty: found.certainty, ..TextFormat::default() };
    let decoded = codec::decode(&bytes, &mut format);
    let mut buffer = TextBuffer::default();
    buffer.format = format.clone();
    buffer.set_decoded(decoded);
    if buffer.encode(&format, codec::Lossy::Refuse).ok().as_deref() != Some(&bytes[..]) {
        return Err(crate::i18n::tr("its encoding couldn't be kept exactly as it is").to_string());
    }
    // Where every byte stays a byte in the text, a search has to look for those bytes.
    let by_bytes = format.charset.keep_bytes;
    let here = SearchOptions {
        pattern: if by_bytes { format.prepare_input(&options.pattern, format.state) } else { options.pattern.clone() },
        replacement: if by_bytes { format.prepare_input(&options.replacement, format.state) } else { options.replacement.clone() },
        whole_word: !by_bytes && options.whole_word,
        regex: !by_bytes && options.regex,
        ..options.clone()
    };
    let count = buffer.replace_all(&here)?;
    if count == 0 {
        return Ok((0, false));
    }
    let Ok(new_bytes) = buffer.encode(&format, codec::Lossy::Refuse) else {
        return Err(crate::i18n::tf!("{} can't hold the replacement text", format.encoding_name()));
    };
    if backup {
        codec::write_file(&free_backup_name(path), &bytes).map_err(|e| crate::i18n::tf!("its backup couldn't be written: {e}"))?;
    }
    codec::write_file(path, &new_bytes).map_err(|e| e.to_string())?;
    Ok((count, backup))
}

/// Replaces in each file on another thread, adding to what the report already holds.
pub fn start_replace(files: Vec<PathBuf>, options: SearchOptions, backup: bool, report: ReplaceReport) -> Arc<ReplaceJob> {
    let job = Arc::new(ReplaceJob { total: AtomicUsize::new(files.len()), report: Mutex::new(report), ..ReplaceJob::default() });
    let worker = job.clone();
    std::thread::spawn(move || {
        for path in files {
            // Trouble with one file doesn't stop the rest.
            let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| replace_in_file_with(&path, &options, backup, Some(&worker))));
            let mut report = worker.report.lock().unwrap();
            match attempt.unwrap_or_else(|_| Err(crate::i18n::tr("something went wrong reading it").to_string())) {
                Ok((0, _)) => {}
                Ok((count, kept)) => {
                    report.files_changed += 1;
                    report.replaced += count;
                    report.backups += usize::from(kept);
                }
                Err(reason) => report.skipped.push((path, reason)),
            }
            drop(report);
            worker.done.fetch_add(1, Ordering::Relaxed);
        }
        worker.finished.store(true, Ordering::SeqCst);
    });
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn name_patterns() {
        assert!(name_matches("main.RS", "*.rs"));
        assert!(name_matches("a.txt", "*.rs; *.txt"));
        assert!(!name_matches("a.txt", "*.rs"));
        assert!(name_matches("anything", ""));
        assert!(name_matches("data1.csv", "data?.csv"));
        assert!(!name_matches("data12.csv", "data?.csv"));
        assert!(name_matches("abcabc", "*abc"));
        assert!(!name_matches("x", "*.*"));
        assert!(name_matches("x.y", "*.*"));
    }

    fn wait(job: &SearchJob) {
        while !job.finished.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn searches_a_folder_and_respects_the_options() {
        let dir = std::env::temp_dir().join(format!("limoniter-findfiles-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.txt"), "first\nneedle here\n").unwrap();
        fs::write(dir.join("b.log"), "needle in a log\n").unwrap();
        fs::write(dir.join("sub").join("c.txt"), "x NEEDLE y needle\n").unwrap();
        fs::write(dir.join("d.bin"), b"needle\x00binary").unwrap();
        let options = SearchOptions { pattern: "needle".into(), ..Default::default() };

        let job = start(dir.clone(), "*.txt".into(), false, &options).unwrap();
        wait(&job);
        let hits = job.hits.lock().unwrap().clone();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].line, hits[0].start, hits[0].end), (1, 0, 6));

        let job = start(dir.clone(), "".into(), true, &options).unwrap();
        wait(&job);
        assert_eq!(job.hits.lock().unwrap().len(), 4, "the binary file is left out");

        let exact = SearchOptions { match_case: true, ..options.clone() };
        let job = start(dir.clone(), "c.txt".into(), true, &exact).unwrap();
        wait(&job);
        assert_eq!(job.hits.lock().unwrap().len(), 1);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bad_pattern_is_reported_before_starting() {
        let options = SearchOptions { pattern: "(".into(), regex: true, ..Default::default() };
        assert!(start(std::env::temp_dir(), "".into(), false, &options).is_err());
    }

    #[test]
    fn big_files_are_searched_as_they_are_read() {
        let dir = std::env::temp_dir().join(format!("limoniter-findbig-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.log");
        let line = "x".repeat(1023);
        let mut data = String::with_capacity((STREAM_ABOVE + 4096) as usize);
        while (data.len() as u64) <= STREAM_ABOVE {
            data.push_str(&line);
            data.push('\n');
        }
        data.push_str("the needle\r\nafter");
        fs::write(&path, data.as_bytes()).unwrap();
        let job = SearchJob::default();
        search_file(&path, &Regex::new("needle").unwrap(), &job);
        let hits = job.hits.lock().unwrap().clone();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "the needle");
        assert_eq!((hits[0].start, hits[0].end), (4, 10));
        assert_eq!(hits[0].line as u64, STREAM_ABOVE / 1024 + 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    fn replace_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-replace-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn swap(pattern: &str, replacement: &str) -> SearchOptions {
        SearchOptions { pattern: pattern.into(), replacement: replacement.into(), ..Default::default() }
    }

    #[test]
    fn a_list_of_files_is_searched_and_a_missing_one_is_counted() {
        let dir = replace_dir("list");
        fs::write(dir.join("a.txt"), "needle\n").unwrap();
        let options = SearchOptions { pattern: "needle".into(), ..Default::default() };
        let job = start_list(vec![dir.join("a.txt"), dir.join("gone.txt")], &options).unwrap();
        wait(&job);
        assert_eq!(job.hits.lock().unwrap().len(), 1);
        assert_eq!(job.files_unreadable.load(Ordering::Relaxed), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replacing_changes_only_the_matches_and_keeps_every_other_byte() {
        let dir = replace_dir("exact");
        let path = dir.join("mixed.txt");
        // Mixed line endings, a stray byte that isn't UTF-8, and no ending on the last line.
        let original: &[u8] = b"cat one\r\ncat\ttwo\nthree \xE9 cat\rlast cat";
        fs::write(&path, original).unwrap();
        assert_eq!(replace_in_file(&path, &SearchOptions { match_case: true, ..swap("cat", "dog") }, false), Ok((4, false)));
        assert_eq!(fs::read(&path).unwrap(), b"dog one\r\ndog\ttwo\nthree \xE9 dog\rlast dog");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_byte_order_mark_and_utf_16_survive() {
        let dir = replace_dir("bom");
        let with_mark = dir.join("mark.txt");
        fs::write(&with_mark, b"\xEF\xBB\xBFcaf\xC3\xA9\r\n").unwrap();
        assert_eq!(replace_in_file(&with_mark, &swap("caf", "CAF"), false), Ok((1, false)));
        assert_eq!(fs::read(&with_mark).unwrap(), b"\xEF\xBB\xBFCAF\xC3\xA9\r\n");
        let wide = dir.join("wide.txt");
        let mut data = vec![0xFF, 0xFE];
        data.extend("hi there\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        fs::write(&wide, &data).unwrap();
        assert_eq!(replace_in_file(&wide, &swap("there", "you"), false), Ok((1, false)));
        let mut wanted = vec![0xFF, 0xFE];
        wanted.extend("hi you\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(fs::read(&wide).unwrap(), wanted);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn backups_hold_the_original_and_never_overwrite_an_earlier_one() {
        let dir = replace_dir("backup");
        let path = dir.join("a.txt");
        fs::write(&path, "one\n").unwrap();
        assert_eq!(replace_in_file(&path, &swap("one", "two"), true), Ok((1, true)));
        assert_eq!(fs::read(dir.join("a.txt.bak")).unwrap(), b"one\n");
        assert_eq!(replace_in_file(&path, &swap("two", "three"), true), Ok((1, true)));
        assert_eq!(fs::read(dir.join("a.txt.bak")).unwrap(), b"one\n", "the first backup stays");
        assert_eq!(fs::read(dir.join("a.txt.bak2")).unwrap(), b"two\n");
        assert_eq!(fs::read(&path).unwrap(), b"three\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn with_no_match_nothing_is_written_at_all() {
        let dir = replace_dir("none");
        let path = dir.join("a.txt");
        fs::write(&path, "one\n").unwrap();
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(replace_in_file(&path, &swap("absent", "x"), true), Ok((0, false)));
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
        assert!(!dir.join("a.txt.bak").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_that_cant_be_done_safely_are_left_alone_and_say_why() {
        let dir = replace_dir("refused");
        let binary = dir.join("b.bin");
        fs::write(&binary, b"cat\x00cat").unwrap();
        assert!(replace_in_file(&binary, &swap("cat", "dog"), false).unwrap_err().contains("binary"));
        assert_eq!(fs::read(&binary).unwrap(), b"cat\x00cat");

        let locked = dir.join("locked.txt");
        fs::write(&locked, "cat").unwrap();
        let mut permissions = fs::metadata(&locked).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&locked, permissions.clone()).unwrap();
        assert!(replace_in_file(&locked, &swap("cat", "dog"), false).unwrap_err().contains("read-only"));
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&locked, permissions).unwrap();

        assert!(replace_in_file(&dir.join("gone.txt"), &swap("cat", "dog"), false).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replacing_a_line_at_a_time_changes_only_the_matches() {
        let dir = replace_dir("big-way");
        let path = dir.join("log.txt");
        let original: &[u8] = b"\xEF\xBB\xBFcat one\r\nplain\ncat\ttwo\rthree \xE9 cat\r\n\n\nlast cat";
        fs::write(&path, original).unwrap();
        let options = SearchOptions { match_case: true, ..swap("cat", "dog") };
        assert_eq!(replace_in_big_file(&path, &options, false, None), Ok((4, false)));
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFdog one\r\nplain\ndog\ttwo\rthree \xE9 dog\r\n\n\nlast dog");
        assert!(!dir.join("log.txt.limoniter-tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_at_a_time_goes_by_the_same_rules_as_opening_the_file() {
        let dir = replace_dir("big-regex");
        let path = dir.join("log.txt");
        fs::write(&path, "a=1\r\nb=2\rc=3\n").unwrap();
        let options = SearchOptions { pattern: "^(.)=(.)$".into(), replacement: "$2=$1".into(), regex: true, ..Default::default() };
        assert_eq!(replace_in_big_file(&path, &options, false, None), Ok((3, false)), "a lone carriage return ends a line");
        assert_eq!(fs::read(&path).unwrap(), b"1=a\r\n2=b\r3=c\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_at_a_time_with_no_match_writes_nothing_and_a_backup_holds_the_original() {
        let dir = replace_dir("big-backup");
        let path = dir.join("log.txt");
        fs::write(&path, "cat\n").unwrap();
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(replace_in_big_file(&path, &swap("absent", "x"), true, None), Ok((0, false)));
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
        assert!(!dir.join("log.txt.bak").exists());
        assert!(!dir.join("log.txt.limoniter-tmp").exists());
        assert_eq!(replace_in_big_file(&path, &swap("cat", "dog"), true, None), Ok((1, true)));
        assert_eq!(fs::read(dir.join("log.txt.bak")).unwrap(), b"cat\n");
        assert_eq!(fs::read(&path).unwrap(), b"dog\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_at_a_time_refuses_what_it_cant_keep_exact() {
        let dir = replace_dir("big-refuse");
        let wide = dir.join("wide.txt");
        let mut data = vec![0xFF, 0xFE];
        data.extend("cat\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        fs::write(&wide, &data).unwrap();
        assert!(replace_in_big_file(&wide, &swap("cat", "dog"), false, None).unwrap_err().contains("UTF-16"));
        assert_eq!(fs::read(&wide).unwrap(), data);
        let binary = dir.join("b.bin");
        fs::write(&binary, b"cat\x00cat").unwrap();
        assert!(replace_in_big_file(&binary, &swap("cat", "dog"), false, None).unwrap_err().contains("binary"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_carries_on_past_a_bad_file_and_reports_it_all() {
        let dir = replace_dir("job");
        fs::write(dir.join("a.txt"), "cat cat\n").unwrap();
        fs::write(dir.join("b.txt"), "cat\n").unwrap();
        fs::write(dir.join("c.txt"), "nothing\n").unwrap();
        let files = vec![dir.join("gone.txt"), dir.join("a.txt"), dir.join("b.txt"), dir.join("c.txt")];
        let job = start_replace(files, swap("cat", "dog"), false, ReplaceReport::default());
        while !job.finished.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let report = job.report.lock().unwrap();
        assert_eq!((report.files_changed, report.replaced, report.skipped.len()), (2, 3, 1));
        assert_eq!(job.done.load(Ordering::Relaxed), 4);
        assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"dog dog\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn results_stop_at_the_limit() {
        let job = SearchJob::default();
        let re = Regex::new("x").unwrap();
        let lines = vec!["x"; MAX_HITS + 5];
        search_lines_ended(Path::new("big"), &lines, &|_| Eol::Lf, &re, &job);
        assert_eq!(job.hits.lock().unwrap().len(), MAX_HITS);
        assert!(job.truncated.load(Ordering::Relaxed));
    }
}

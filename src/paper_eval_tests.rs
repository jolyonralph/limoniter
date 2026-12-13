//! Measuring the reader on a real magazine, against the tapes typists made from it. These tests are ignored: the
//! magazine, its pages, the tapes and anything read from them stay outside the tree. `LIMONITER_PAPER` is the PDF;
//! `LIMONITER_EVAL` a JSON file naming each listing's boxes (pixels of its page as printed, at the scan's own
//! resolution), the file of its program lines as the Spectrum's LIST prints them (from its tape), and which half
//! of the set it's in. The tab's own steps are measured: each box read, every box put right with the BASIC, then
//! checked for doubts.

use super::*;
use crate::paper_read::Machine;

#[derive(serde::Deserialize)]
struct Set {
    listings: Vec<Listing>,
}

#[derive(serde::Deserialize, Clone)]
struct Listing {
    name: String,
    /// "tune" or "test".
    half: String,
    /// The program lines, one a line, relative to the JSON's folder. `{u:A}` is a user-defined graphic (printed as
    /// its small letter, underlined), `{g:8F}` a block graphic.
    truth: String,
    /// Where the print and the tape differ (the typist put something right, or added a line): `= line` replaces the
    /// line of that number with the print's, `- number` takes a line out, `+ line` adds one.
    #[serde(default)]
    except: Option<String>,
    /// Each box: the page as printed (counted from 1) and `[left, top, right, bottom]` in its pixels.
    boxes: Vec<(usize, [u32; 4])>,
}

/// What one listing scored.
#[derive(Clone, Debug, Default)]
struct Score {
    chars: usize,
    right: usize,
    errors: usize,
    raw_right: usize,
    lines: usize,
    exact: usize,
    read_lines: usize,
    tokenise: usize,
    doubts: usize,
    wrong_undoubted: usize,
    seconds: f32,
}

impl Score {
    fn add(&mut self, o: &Score) {
        self.chars += o.chars;
        self.right += o.right;
        self.errors += o.errors;
        self.raw_right += o.raw_right;
        self.lines += o.lines;
        self.exact += o.exact;
        self.read_lines += o.read_lines;
        self.tokenise += o.tokenise;
        self.doubts += o.doubts;
        self.wrong_undoubted += o.wrong_undoubted;
        self.seconds += o.seconds;
    }

    fn row(&self, name: &str) -> String {
        let pc = |a: usize, b: usize| 100.0 * a as f32 / b.max(1) as f32;
        format!(
            "{name:<14} chars {:>5}/{:<5} {:>5.1}% (raw {:>5.1}%, errors {:>4})  lines exact {:>3}/{:<3} tokenise {:>3}/{:<3}  doubts {:>4}  wrong undoubted {:>3}  {:>5.1}s",
            self.right,
            self.chars,
            pc(self.right, self.chars),
            pc(self.raw_right, self.chars),
            self.errors,
            self.exact,
            self.lines,
            self.tokenise,
            self.read_lines,
            self.doubts,
            self.wrong_undoubted,
            self.seconds
        )
    }
}

/// A truth character that any reading matches, and that isn't counted; and one that stands for any number of
/// characters (a string the magazine printed in its own notation for graphics).
const ANY: char = '\u{FFFD}';
const RUN: char = '\u{FFFC}';

/// What pairing a read character with a truth character costs: nothing for the same, or for one not counted.
fn unlike(read: char, truth: char) -> f32 {
    if read == truth || truth == ANY { 0.0 } else { 1.0 }
}

/// A truth line with its escapes made into the characters the print shows.
fn unescape(line: &str, font: &Font) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let inner = &rest[open + 1..open + close];
        if inner == "*" {
            out.push(RUN);
            rest = &rest[open + close + 1..];
            continue;
        }
        if let Some(count) = inner.strip_prefix('?') {
            // Characters the print shows in its own way (a magazine's notation for graphics): not counted.
            out.extend(std::iter::repeat_n(ANY, count.parse().unwrap_or(1)));
            rest = &rest[open + close + 1..];
            continue;
        }
        match inner.split_once(':') {
            Some(("u", letter)) => out.push_str(&letter.to_lowercase()),
            Some(("g", code)) => {
                let code = u8::from_str_radix(code, 16).unwrap_or(0x80);
                out.push(font.glyphs.iter().find(|g| g.code == code).map_or(' ', |g| g.ch));
            }
            _ => out.push('?'),
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// A tape's line with each string that holds graphics (`{u:…}`, `{g:…}`) made `{*}`: magazines printed those in
/// their own ways (underlined letters, `(4*g8)`, `(ga:sp:ga)`), which the tape can't say.
fn graphics_as_any(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('"') {
        out.push_str(&rest[..=open]);
        let after = &rest[open + 1..];
        // A string's end: the next quote not doubled.
        let mut end = None;
        let chars: Vec<(usize, char)> = after.char_indices().collect();
        let mut k = 0;
        while k < chars.len() {
            if chars[k].1 == '"' {
                if chars.get(k + 1).is_some_and(|c| c.1 == '"') {
                    k += 2;
                    continue;
                }
                end = Some(chars[k].0);
                break;
            }
            k += 1;
        }
        let Some(end) = end else {
            out.push_str(after);
            return out;
        };
        let inside = &after[..end];
        if inside.contains("{u:") || inside.contains("{g:") {
            out.push_str("{*}");
        } else {
            out.push_str(inside);
        }
        out.push('"');
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn number_of(line: &str) -> Option<u32> {
    line.split_whitespace().next()?.parse().ok()
}

/// The listing's program lines as printed: the tape's, with the exceptions.
fn truth_of(folder: &Path, listing: &Listing, font: &Font) -> Vec<String> {
    let text = std::fs::read_to_string(folder.join(&listing.truth)).expect("the truth file");
    // Only the tape's first program: a second is a copy, kept in case the first won't load.
    let mut headers = 0;
    let mut lines: Vec<String> = text
        .lines()
        .take_while(|l| {
            headers += usize::from(l.starts_with("==="));
            headers < 2
        })
        .filter(|l| !l.starts_with("===") && !l.trim().is_empty())
        .map(|l| unescape(&graphics_as_any(l.trim_end()), font))
        .collect();
    if let Some(except) = &listing.except
        && let Ok(text) = std::fs::read_to_string(folder.join(except))
    {
        for each in text.lines() {
            let Some((how, rest)) = each.split_at_checked(2) else { continue };
            let rest = unescape(rest.trim_end(), font);
            match how {
                "= " => {
                    let n = number_of(&rest);
                    if let Some(at) = lines.iter().position(|l| number_of(l) == n) {
                        lines[at] = rest;
                    } else {
                        panic!("{}: no line {n:?} to replace", listing.name);
                    }
                }
                "- " => {
                    let n: u32 = rest.trim().parse().expect("a line number");
                    lines.retain(|l| number_of(l) != Some(n));
                }
                "+ " => {
                    let n = number_of(&rest);
                    let at = lines.iter().position(|l| number_of(l) > n).unwrap_or(lines.len());
                    lines.insert(at, rest);
                }
                _ => {}
            }
        }
    }
    lines
}

/// The cheapest alignment of two sequences: pairs (the same or not), and items only one has.
fn align<T>(a: &[T], b: &[T], cost: impl Fn(&T, &T) -> f32, gap: f32) -> Vec<(Option<usize>, Option<usize>)> {
    let (n, m) = (a.len(), b.len());
    let mut table = vec![0.0f32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in 0..=n {
        for j in 0..=m {
            table[at(i, j)] = match (i, j) {
                (0, 0) => 0.0,
                (0, _) => table[at(0, j - 1)] + gap,
                (_, 0) => table[at(i - 1, 0)] + gap,
                _ => (table[at(i - 1, j - 1)] + cost(&a[i - 1], &b[j - 1])).min(table[at(i - 1, j)] + gap).min(table[at(i, j - 1)] + gap),
            };
        }
    }
    let mut steps = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && (table[at(i, j)] - (table[at(i - 1, j - 1)] + cost(&a[i - 1], &b[j - 1]))).abs() < 1e-4 {
            steps.push((Some(i - 1), Some(j - 1)));
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && (table[at(i, j)] - (table[at(i - 1, j)] + gap)).abs() < 1e-4 {
            steps.push((Some(i - 1), None));
            i -= 1;
        } else {
            steps.push((None, Some(j - 1)));
            j -= 1;
        }
    }
    steps.reverse();
    steps
}

/// A read line against a truth line, character by character: as `align`, but a truth `RUN` takes in any number of
/// read characters (each paired with it) for nothing, and characters paired with `ANY` or `RUN` cost nothing.
fn char_align(a: &[char], b: &[char]) -> Vec<(Option<usize>, Option<usize>)> {
    let (n, m) = (a.len(), b.len());
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let mut table = vec![0.0f32; (n + 1) * (m + 1)];
    let gap_b = |j: usize| if b[j] == ANY || b[j] == RUN { 0.0 } else { 1.0 };
    for i in 0..=n {
        for j in 0..=m {
            table[at(i, j)] = match (i, j) {
                (0, 0) => 0.0,
                (0, _) => table[at(0, j - 1)] + gap_b(j - 1),
                (_, 0) => table[at(i - 1, 0)] + 1.0,
                _ => {
                    let pair = table[at(i - 1, j - 1)] + unlike(a[i - 1], b[j - 1]).min(if b[j - 1] == RUN { 0.0 } else { 1.0 });
                    let absorb = if b[j - 1] == RUN { table[at(i - 1, j)] } else { f32::MAX };
                    pair.min(table[at(i - 1, j)] + 1.0).min(table[at(i, j - 1)] + gap_b(j - 1)).min(absorb)
                }
            };
        }
    }
    let mut steps = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        let here = table[at(i, j)];
        if i > 0 && j > 0 && b[j - 1] == RUN && (here - table[at(i - 1, j)]).abs() < 1e-4 {
            steps.push((Some(i - 1), Some(j - 1)));
            i -= 1;
        } else if i > 0 && j > 0 && (here - (table[at(i - 1, j - 1)] + unlike(a[i - 1], b[j - 1]).min(if b[j - 1] == RUN { 0.0 } else { 1.0 }))).abs() < 1e-4 {
            steps.push((Some(i - 1), Some(j - 1)));
            (i, j) = (i - 1, j - 1);
        } else if j > 0 && (here - (table[at(i, j - 1)] + gap_b(j - 1))).abs() < 1e-4 {
            steps.push((None, Some(j - 1)));
            j -= 1;
        } else {
            steps.push((Some(i - 1), None));
            i -= 1;
        }
    }
    steps.reverse();
    steps
}

/// How many characters of a read line are wrong against a truth line (characters not counted aside).
fn edits(a: &[char], b: &[char]) -> usize {
    char_align(a, b)
        .iter()
        .filter(|s| match s {
            (Some(i), Some(j)) => a[*i] != b[*j] && b[*j] != ANY && b[*j] != RUN,
            (None, Some(j)) => b[*j] != ANY && b[*j] != RUN,
            _ => true,
        })
        .count()
}

/// Program lines read against the truth's: (chars right, errors, exact lines, and for each read line the indexes
/// of its characters that are wrong, with a place just before a character the reading left out).
fn compare(read: &[String], truth: &[String]) -> (usize, usize, usize, Vec<Vec<usize>>) {
    let r: Vec<Vec<char>> = read.iter().map(|l| l.chars().collect()).collect();
    let t: Vec<Vec<char>> = truth.iter().map(|l| l.chars().collect()).collect();
    let pairs = align(&r, &t, |a, b| 2.0 * edits(a, b) as f32 / a.len().max(b.len()).max(1) as f32, 1.0);
    let (mut right, mut errors, mut exact) = (0, 0, 0);
    let mut wrong: Vec<Vec<usize>> = vec![Vec::new(); read.len()];
    for pair in pairs {
        match pair {
            (Some(i), Some(j)) => {
                exact += usize::from(edits(&r[i], &t[j]) == 0);
                for step in char_align(&r[i], &t[j]) {
                    match step {
                        (Some(_), Some(b)) if t[j][b] == ANY || t[j][b] == RUN => {}
                        (None, Some(b)) if t[j][b] == ANY || t[j][b] == RUN => {}
                        (Some(a), Some(b)) if r[i][a] == t[j][b] => right += 1,
                        (Some(a), _) => {
                            errors += 1;
                            wrong[i].push(a);
                        }
                        (None, Some(_)) => {
                            errors += 1;
                            // Left out: the place is the character after it.
                            let place = wrong[i].last().map_or(0, |&w| w + 1);
                            wrong[i].push(place);
                        }
                        (None, None) => {}
                    }
                }
            }
            (Some(i), None) => {
                errors += r[i].len();
                wrong[i].extend(0..r[i].len());
            }
            (None, Some(j)) => errors += t[j].iter().filter(|&&c| c != ANY && c != RUN).count(),
            (None, None) => {}
        }
    }
    (right, errors, exact, wrong)
}

fn tokenises(line: &str) -> bool {
    crate::basic::tokenise_spectrum(&[line], crate::basic::ZxDialect::Spectrum).is_ok()
}

type Rasters = std::sync::Mutex<HashMap<usize, Arc<PageRaster>>>;

fn raster(pdf: &PdfFile, rasters: &Rasters, page: usize) -> Arc<PageRaster> {
    if let Some(r) = rasters.lock().unwrap().get(&page) {
        return r.clone();
    }
    let made = Arc::new(render_page(pdf, page - 1).expect("the page"));
    rasters.lock().unwrap().insert(page, made.clone());
    made
}

/// Reads a listing as the tab does and scores it.
fn evaluate(pdf: &PdfFile, rasters: &Rasters, folder: &Path, listing: &Listing, show: Option<&Path>) -> Score {
    let font = Font::spectrum();
    let truth = truth_of(folder, listing, &font);
    let started = std::time::Instant::now();
    let mut boxes: Vec<Box_> = Vec::new();
    let jobs: Vec<(Arc<PageRaster>, [f32; 4], usize)> = listing
        .boxes
        .iter()
        .map(|&(page, px)| {
            let raster = raster(pdf, rasters, page);
            let rect = [px[0] as f32 / raster.width as f32, px[1] as f32 / raster.height as f32, px[2] as f32 / raster.width as f32, px[3] as f32 / raster.height as f32];
            (raster, rect, page)
        })
        .collect();
    // As the tab reads a listing's boxes asked for together.
    let results: Vec<Result<Done, String>> = if crate::paper_read::knob("pool", 1.0) > 0.5 {
        read_ours_together(&jobs.iter().map(|(r, rect, _)| (r.clone(), *rect)).collect::<Vec<_>>(), Machine::Spectrum, &[], None)
    } else {
        jobs.iter().map(|(r, rect, _)| read_ours(r, *rect, Machine::Spectrum, &[], None)).collect()
    };
    for ((_, rect, page), result) in jobs.iter().zip(results) {
        let done = result.expect("a reading");
        let mut b = Box_::new(page - 1, *rect);
        b.rows = done.rows;
        b.columns = done.columns;
        b.grid = done.grid;
        b.crop = Some(done.crop);
        b.page_px = Some(done.page_px);
        b.how = "ours".into();
        boxes.push(b);
    }
    let raw_readings: Vec<Reading> = boxes.iter().map(Box_::reading).collect();
    let raw = paper_check::check(&raw_readings, Machine::Spectrum);
    correct_boxes(&mut boxes, Machine::Spectrum);
    let seconds = started.elapsed().as_secs_f32();
    let readings: Vec<Reading> = boxes.iter().map(Box_::reading).collect();
    let checked = paper_check::check(&readings, Machine::Spectrum);
    let read: Vec<String> = checked.lines.iter().map(|l| l.text.clone()).collect();
    let raw_lines: Vec<String> = raw.lines.iter().map(|l| l.text.clone()).collect();
    let (right, errors, exact, wrong) = compare(&read, &truth);
    let (raw_right, _, _, _) = compare(&raw_lines, &truth);
    let width = boxes.first().map_or(32, |b| b.columns.max(1));
    // A wrong character is doubted when a doubt is on its cell or the one beside it.
    let doubted = |line: &paper_check::Joined, index: usize| -> bool {
        let k = (index / width).min(line.rows.len() - 1);
        let (part, row) = line.rows[k];
        let column = index - k * width;
        checked.doubts.iter().any(|d| d.part == part && d.row == row && d.column.abs_diff(column) <= 1)
    };
    let mut wrong_undoubted = 0;
    for (i, line) in checked.lines.iter().enumerate() {
        wrong_undoubted += wrong[i].iter().filter(|&&w| !doubted(line, w)).count();
    }
    if let Some(out) = show {
        let mut text = String::new();
        let pairs = align(&read.iter().map(|l| l.chars().collect::<Vec<_>>()).collect::<Vec<_>>(), &truth.iter().map(|l| l.chars().collect::<Vec<_>>()).collect::<Vec<_>>(), |a, b| 2.0 * edits(a, b) as f32 / a.len().max(b.len()).max(1) as f32, 1.0);
        // Where a read line is on its page, in pixels: page, left, top, right, bottom.
        let place = |i: usize| -> String {
            let line = &checked.lines[i];
            let (first, last) = (line.rows[0], line.rows[line.rows.len() - 1]);
            let (a, b) = (&boxes[first.0], &boxes[last.0]);
            let [w, h] = a.page_px.unwrap_or([1, 1]);
            let (r0, r1) = (a.rows[first.1].rect, b.rows[last.1].rect);
            format!("@{} {} {} {} {}", a.page + 1, (r0[0] * w as f32) as i32, (r0[1] * h as f32) as i32, (r1[2] * w as f32) as i32, (r1[3] * h as f32) as i32)
        };
        for pair in pairs {
            match pair {
                (Some(i), Some(j)) if edits(&read[i].chars().collect::<Vec<_>>(), &truth[j].chars().collect::<Vec<_>>()) == 0 => text += &format!("  {}\n", read[i]),
                (Some(i), Some(j)) => text += &format!("* {}\n= {}\n{}\n", read[i], truth[j], place(i)),
                (Some(i), None) => text += &format!("+ {}\n{}\n", read[i], place(i)),
                (None, Some(j)) => text += &format!("- {}\n", truth[j]),
                (None, None) => {}
            }
        }
        std::fs::write(out.join(format!("{}.txt", listing.name)), text).expect("written");
    }
    Score {
        chars: truth.iter().map(|l| l.chars().filter(|&c| c != ANY && c != RUN).count()).sum(),
        right,
        errors,
        raw_right,
        lines: truth.len(),
        exact,
        read_lines: read.len(),
        tokenise: read.iter().filter(|l| tokenises(l)).count(),
        doubts: checked.doubts.len(),
        wrong_undoubted,
        seconds,
    }
}

/// The whole set, each half's totals and each listing's. `LIMONITER_EVAL_ONLY` (names separated by commas) reads
/// only those; `LIMONITER_EVAL_SHOW` a folder to write each listing's lines into, read beside the truth.
#[test]
#[ignore]
fn the_magazines_listings_against_their_tapes() {
    let (Ok(pdf), Ok(set)) = (std::env::var("LIMONITER_PAPER"), std::env::var("LIMONITER_EVAL")) else {
        eprintln!("LIMONITER_PAPER and LIMONITER_EVAL aren't set");
        return;
    };
    let folder = Path::new(&set).parent().unwrap().to_path_buf();
    let set: Set = serde_json::from_str(&std::fs::read_to_string(&set).expect("the set")).expect("a set");
    let only: Vec<String> = std::env::var("LIMONITER_EVAL_ONLY").map(|s| s.split(',').map(str::to_string).collect()).unwrap_or_default();
    let show = std::env::var("LIMONITER_EVAL_SHOW").ok().map(PathBuf::from);
    if let Some(show) = &show {
        std::fs::create_dir_all(show).expect("the show folder");
    }
    let pdf = PdfFile::open(std::fs::read(&pdf).expect("the PDF")).expect("a PDF");
    let rasters: Rasters = std::sync::Mutex::new(HashMap::new());
    let listings: Vec<Listing> = set.listings.iter().filter(|l| only.is_empty() || only.contains(&l.name)).cloned().collect();
    let threads = std::env::var("LIMONITER_EVAL_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(4usize);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let scores: std::sync::Mutex<Vec<(usize, Score)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(listing) = listings.get(k) else { break };
                    let score = evaluate(&pdf, &rasters, &folder, listing, show.as_deref());
                    scores.lock().unwrap().push((k, score));
                }
            });
        }
    });
    let mut scores = scores.into_inner().unwrap();
    scores.sort_by_key(|s| s.0);
    for half in ["tune", "test"] {
        let mut total = Score::default();
        for (k, score) in scores.iter().filter(|(k, _)| listings[*k].half == half) {
            eprintln!("{}", score.row(&listings[*k].name));
            total.add(score);
        }
        eprintln!("{}\n", total.row(&format!("== {half}")));
    }
}

/// The prescan's blocks on some pages (`LIMONITER_EVAL_PAGES`, as printed, separated by commas), in pixels.
#[test]
#[ignore]
fn the_prescans_blocks_on_pages() {
    let (Ok(pdf), Ok(pages)) = (std::env::var("LIMONITER_PAPER"), std::env::var("LIMONITER_EVAL_PAGES")) else {
        return;
    };
    let pdf = PdfFile::open(std::fs::read(&pdf).expect("the PDF")).expect("a PDF");
    for page in pages.split(',').filter_map(|p| p.trim().parse::<usize>().ok()) {
        let raster = render_page(&pdf, page - 1).expect("the page");
        let (w, h) = (raster.width as f32, raster.height as f32);
        for block in paper_prescan::prescan(&raster.grey) {
            let r = block.rect;
            eprintln!("page {page} ({}x{}): [{}, {}, {}, {}] strength {:.2}", raster.width, raster.height, (r[0] * w).round(), (r[1] * h).round(), (r[2] * w).round(), (r[3] * h).round(), block.strength);
        }
    }
}

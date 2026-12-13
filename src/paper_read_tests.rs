use super::*;

/// A small random number maker, so the pictures are the same every run.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// From 0 up to 1.
    pub(crate) fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// A normal spread, middle 0 and spread 1.
    fn normal(&mut self) -> f32 {
        let (a, b) = (self.unit().max(1e-6), self.unit());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }

    pub(crate) fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// How a synthetic listing is printed and scanned.
#[derive(Clone, Debug)]
pub(crate) struct Print {
    /// A dot's size in pixels, across and down.
    pub(crate) dot: [f32; 2],
    /// From one printed row to the next, in dots (8 on a ZX Printer, more on printers that leave a gap).
    pub(crate) row_pitch: f32,
    /// Clockwise, in degrees.
    pub(crate) angle: f32,
    /// The scan's blur, in pixels.
    pub(crate) blur: f32,
    /// How faint the faintest ink is, from 0 (none faint) to 1.
    pub(crate) fade: f32,
    /// How much each dot's own darkness varies, from 0 to 1.
    pub(crate) patchy: f32,
    pub(crate) uneven: bool,
    pub(crate) specks: usize,
    /// A box's line this many pixels from the text, on the left and at the top.
    pub(crate) border: Option<f32>,
    /// The scan's grain, in grey levels.
    pub(crate) noise: f32,
}

impl Default for Print {
    fn default() -> Print {
        Print { dot: [1.2, 1.2], row_pitch: 8.0, angle: 0.0, blur: 0.5, fade: 0.0, patchy: 0.0, uneven: false, specks: 0, border: None, noise: 4.0 }
    }
}

/// Draws rows of text in a font as a printer and a scanner would: each dot a square of ink, the ink patchy and
/// faint in places, blurred, on uneven paper, turned, with specks and a box line close by.
pub(crate) fn print(rows: &[Vec<u8>], font: &Font, columns: usize, how: &Print, seed: u64) -> Grey {
    let mut rng = Rng(seed | 1);
    let margin = 10.0;
    let text_width = columns as f32 * 8.0 * how.dot[0];
    let text_height = rows.len() as f32 * how.row_pitch * how.dot[1];
    let width = (text_width + 2.0 * margin + text_height * how.angle.to_radians().sin().abs()).ceil() as usize;
    let height = (text_height + 2.0 * margin + text_width * how.angle.to_radians().sin().abs()).ceil() as usize;
    let bits_of = |code: u8| font.glyphs.iter().find(|g| g.code == code).map_or([0; 8], |g| g.bits);
    // Each dot's own darkness.
    let strengths: Vec<f32> = (0..rows.len() * columns * 64).map(|_| 1.0 - how.patchy * rng.unit()).collect();
    let (sin, cos) = how.angle.to_radians().sin_cos();
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let mut cover = vec![0.0f32; width * height];
    let steps = 4;
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0;
            for sy in 0..steps {
                for sx in 0..steps {
                    let (px, py) = (x as f32 + (sx as f32 + 0.5) / steps as f32 - cx, y as f32 + (sy as f32 + 0.5) / steps as f32 - cy);
                    // Into the text's own frame, turned back.
                    let (u, v) = (px * cos + py * sin + cx - margin, -px * sin + py * cos + cy - margin);
                    if u < 0.0 || v < 0.0 {
                        continue;
                    }
                    let (column, j) = ((u / how.dot[0]) as usize / 8, (u / how.dot[0]) as usize % 8);
                    let row = (v / (how.row_pitch * how.dot[1])) as usize;
                    let i = ((v - row as f32 * how.row_pitch * how.dot[1]) / how.dot[1]) as usize;
                    if row >= rows.len() || column >= columns || i >= 8 {
                        continue;
                    }
                    let Some(&code) = rows[row].get(column) else { continue };
                    if bits_of(code)[i] & (0x80 >> j) != 0 {
                        sum += strengths[(row * columns + column) * 64 + i * 8 + j];
                    }
                }
            }
            cover[y * width + x] = sum / (steps * steps) as f32;
        }
    }
    if let Some(gap) = how.border {
        // A line three pixels thick, on the left and the top, turned with the text.
        for y in 0..height {
            for x in 0..width {
                let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let (u, v) = (px * cos + py * sin + cx - margin, -px * sin + py * cos + cy - margin);
                let near_left = (-gap - 3.0..-gap).contains(&u) && v > -gap - 3.0 && v < text_height;
                let near_top = (-gap - 3.0..-gap).contains(&v) && u > -gap - 3.0 && u < text_width;
                if near_left || near_top {
                    cover[y * width + x] = 1.0;
                }
            }
        }
    }
    // Dust: a pixel each, some as dark as the ink. (A speck as big as a printer's dot can't be told from one.)
    for _ in 0..how.specks {
        let (x, y) = (rng.below(width), rng.below(height));
        cover[y * width + x] = 0.5 + 0.5 * rng.unit();
    }
    let cover = gaussian(&cover, width, height, how.blur);
    let pixels = (0..width * height)
        .map(|i| {
            let (x, y) = ((i % width) as f32, (i / width) as f32);
            let paper = if how.uneven { 235.0 - 40.0 * x / width as f32 - 15.0 * (y / 60.0).sin() } else { 235.0 };
            let faint = 1.0 - how.fade * (0.5 + 0.5 * (x / 41.0 + y / 67.0).sin());
            let ink = 40.0;
            let grey = paper - (paper - ink) * cover[i] * faint + how.noise * rng.normal();
            grey.round().clamp(0.0, 255.0) as u8
        })
        .collect();
    Grey { width: width as u32, height: height as u32, pixels }
}

/// A Gaussian blur, across then down.
fn gaussian(values: &[f32], width: usize, height: usize, sigma: f32) -> Vec<f32> {
    if sigma < 0.05 {
        return values.to_vec();
    }
    let reach = (3.0 * sigma).ceil() as i32;
    let kernel: Vec<f32> = (-reach..=reach).map(|k| (-(k * k) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / total).collect();
    let pass = |values: &[f32], across: bool| -> Vec<f32> {
        (0..width * height)
            .map(|i| {
                let (x, y) = ((i % width) as i32, (i / width) as i32);
                kernel
                    .iter()
                    .enumerate()
                    .map(|(k, w)| {
                        let d = k as i32 - reach;
                        let (nx, ny) = if across { ((x + d).clamp(0, width as i32 - 1), y) } else { (x, (y + d).clamp(0, height as i32 - 1)) };
                        w * values[ny as usize * width + nx as usize]
                    })
                    .sum()
            })
            .collect()
    };
    pass(&pass(values, true), false)
}

/// A made-up Spectrum listing as the Spectrum prints it: line numbers right-aligned in four columns, keywords with
/// spaces round them, strings with runs of spaces, DATA lines, every printable character somewhere, wrapped at
/// the width.
fn listing(rng: &mut Rng, lines: usize, width: usize) -> Vec<String> {
    let words = ["sword", "Ogre", "dragon", "the cave", "GOLD", "lamp", "Troll", "bit", "hit", "x", "Score", "a$", "q", "jumpy", "Zap!"];
    let mut out = Vec::new();
    let mut number = 10;
    let printable: Vec<char> = (0x20u8..0x7F).map(|b| if b == 0x60 { '£' } else if b == 0x5E { '↑' } else { b as char }).chain(['©']).collect();
    for k in 0..lines {
        let mut text = format!("{number:>4} ");
        let variable = (b'a' + rng.below(26) as u8) as char;
        match rng.below(9) {
            0 => text += &format!("LET {variable}={}*{}+{}", rng.below(99), rng.below(9), rng.below(999)),
            1 => text += &format!("PRINT AT {},{};\"{}{}{}\"", rng.below(22), rng.below(32), rng.pick(&words), " ".repeat(1 + rng.below(6)), rng.pick(&words)),
            2 => text += &format!("DATA \"{}\",\"{}\",{},{},{}", rng.pick(&words), rng.pick(&words), rng.below(20), rng.below(20), rng.below(200)),
            3 => text += &format!("IF {variable}<{} THEN GO TO {}", rng.below(50), 10 * (1 + rng.below(90))),
            4 => text += &format!("FOR {variable}=1 TO {}: NEXT {variable}", rng.below(100)),
            5 => text += &format!("INPUT \"{}?\";{variable}$", rng.pick(&words)),
            6 => {
                // Every printable character, a stretch at a time.
                let start = (k * 23) % printable.len();
                let stretch: String = printable.iter().cycle().skip(start).take(23).filter(|c| **c != '"').collect();
                text += &format!("REM {stretch}");
            }
            7 => text += &format!("PRINT \"{}\";TAB {};{variable};\"{}\"", " ".repeat(rng.below(9)), rng.below(30), rng.pick(&words)),
            _ => text += &format!("LET {variable}$=\"{}{}\": BEEP .{},{}", rng.pick(&words), " ".repeat(rng.below(12)), rng.below(9), rng.below(24)),
        }
        number += 10 * (1 + rng.below(3));
        let chars: Vec<char> = text.chars().collect();
        for row in chars.chunks(width) {
            out.push(row.iter().collect::<String>());
        }
    }
    out
}

/// Text as a font's codes.
pub(crate) fn codes(text: &str, font: &Font) -> Vec<u8> {
    text.chars().map(|c| font.glyphs.iter().find(|g| g.ch == c).map_or(b'?', |g| g.code)).collect()
}

/// How a reading compares with what was printed: the cells right, the cells, and the wrong ones read surely.
#[derive(Debug, Default)]
struct Score {
    right: usize,
    total: usize,
    wrong: Vec<String>,
    wrong_but_sure: Vec<String>,
    right_but_unsure: usize,
}

fn score(reading: &Reading, truth: &[String]) -> Score {
    let mut score = Score::default();
    for (r, expected) in truth.iter().enumerate() {
        let expected: Vec<char> = expected.chars().collect();
        let line = reading.lines.get(r);
        let length = expected.len().max(line.map_or(0, |l| l.text.chars().count()));
        for c in 0..length {
            let want = expected.get(c).copied().unwrap_or(' ');
            let read = line.and_then(|l| l.chars.get(c));
            let (got, sure) = read.map_or((' ', 1.0), |r| (r.ch, r.sure));
            score.total += 1;
            if got == want {
                score.right += 1;
                if sure < DOUBT {
                    score.right_but_unsure += 1;
                }
            } else {
                let note = format!("row {r} column {c}: '{want}' read as '{got}' ({sure:.2}, then {:?})", read.and_then(|r| r.second));
                if sure >= DOUBT {
                    score.wrong_but_sure.push(note.clone());
                }
                score.wrong.push(note);
            }
        }
    }
    score
}

fn check_print(name: &str, how: &Print, seed: u64) -> Score {
    let font = Font::spectrum();
    let mut rng = Rng(seed);
    let rows = listing(&mut rng, 14, 32);
    let image = print(&rows.iter().map(|r| codes(r, &font)).collect::<Vec<_>>(), &font, 32, how, seed);
    // To look at a print: `LIMONITER_PAPER_DUMP` names a folder for it, as a PGM.
    if let Ok(folder) = std::env::var("LIMONITER_PAPER_DUMP") {
        let mut pgm = format!("P5 {} {} 255\n", image.width, image.height).into_bytes();
        pgm.extend(&image.pixels);
        std::fs::write(format!("{folder}/{}.pgm", name.replace(' ', "-")), pgm).expect("the dump");
    }
    let reading = read(&image, &font, Some(32));
    let result = score(&reading, &rows);
    assert_eq!(reading.lines.len(), rows.len(), "{name}: rows found");
    // Each cell's place is inside the picture, in order along its row, and inside its row's.
    let (w, h) = (image.width as f32, image.height as f32);
    for line in &reading.lines {
        assert!(line.rect[0] > -2.0 && line.rect[1] > -2.0 && line.rect[2] < w + 2.0 && line.rect[3] < h + 2.0, "{name}: {:?}", line.rect);
        for pair in line.chars.windows(2) {
            assert!(pair[0].rect[0] < pair[1].rect[0], "{name}: cells in order");
        }
        assert!(line.chars.iter().all(|c| c.rect[0] >= line.rect[0] - 0.01 && c.rect[2] <= line.rect[2] + 0.01));
    }
    eprintln!("{name}: {} of {} right, {} wrong but sure, {} right but unsure", result.right, result.total, result.wrong_but_sure.len(), result.right_but_unsure);
    for wrong in &result.wrong {
        eprintln!("  {wrong}");
    }
    result
}

#[test]
fn the_spectrum_font_has_its_own_letters() {
    let font = Font::spectrum();
    assert_eq!(font.glyphs[0].ch, ' ');
    let of = |ch: char| font.glyphs.iter().find(|g| g.ch == ch).map(|g| g.code);
    assert_eq!(of('£'), Some(0x60));
    assert_eq!(of('↑'), Some(0x5E));
    assert_eq!(of('©'), Some(0x7F));
    assert_eq!(of('\u{2588}'), Some(0x8F), "the full block");
    assert_eq!(of('\u{259D}'), Some(0x81), "the top right quarter");
    assert_eq!(of('A'), Some(0x41));
    assert_eq!(font.glyphs.len(), 96 + 15, "0x80 looks like a space, so it isn't there twice");
    assert_eq!(font.glyphs.iter().find(|g| g.ch == 'A').unwrap().bits, crate::zx_screen::glyph('A'));
}

#[test]
fn a_clean_print_reads_exactly() {
    let result = check_print("clean", &Print { dot: [2.0, 2.0], blur: 0.3, noise: 2.0, ..Print::default() }, 7);
    assert!(result.wrong.is_empty());
}

/// The prints the reader must cope with: at least 99.5% right, and every wrong character marked unsure.
#[test]
fn hard_prints_read_well_and_doubt_what_they_get_wrong() {
    let prints = [
        ("small dots", Print { dot: [1.0, 1.0], blur: 0.6, noise: 6.0, ..Print::default() }),
        ("tall dots and a gap between rows", Print { dot: [1.0, 1.5], row_pitch: 9.0, blur: 0.6, noise: 6.0, ..Print::default() }),
        ("large dots, faded", Print { dot: [1.6, 1.6], fade: 0.6, patchy: 0.3, noise: 5.0, ..Print::default() }),
        ("blurred", Print { dot: [1.3, 1.3], blur: 0.9, noise: 4.0, ..Print::default() }),
        ("uneven paper and specks", Print { dot: [1.2, 1.4], uneven: true, specks: 60, ..Print::default() }),
        ("a box line close by", Print { dot: [1.2, 1.2], border: Some(3.0), ..Print::default() }),
        ("skewed two degrees", Print { dot: [1.2, 1.3], angle: 2.0, ..Print::default() }),
        ("skewed the other way", Print { dot: [1.1, 1.5], row_pitch: 9.0, angle: -1.3, uneven: true, ..Print::default() }),
        ("everything at once", Print { dot: [1.1, 1.4], row_pitch: 9.0, angle: 1.0, blur: 0.6, fade: 0.4, patchy: 0.25, uneven: true, specks: 30, border: Some(4.0), noise: 6.0 }),
    ];
    let (mut right, mut total, mut sure_but_wrong) = (0, 0, Vec::new());
    for (k, (name, how)) in prints.iter().enumerate() {
        let result = check_print(name, how, 100 + k as u64);
        right += result.right;
        total += result.total;
        sure_but_wrong.extend(result.wrong_but_sure.iter().map(|w| format!("{name}: {w}")));
    }
    eprintln!("all: {right} of {total} right");
    assert!(right as f32 >= 0.995 * total as f32, "{right} of {total} right");
    assert!(sure_but_wrong.is_empty(), "read wrongly but surely: {sure_but_wrong:#?}");
}

/// One box of page 57 of Sinclair Programs, March 1984 (the person's own scan): its name and where it is.
const PAGE_57_BOXES: [(&str, [u32; 4]); 5] = [("A", [334, 132, 603, 712]), ("B", [603, 132, 875, 712]), ("C", [49, 1018, 320, 1313]), ("D", [320, 1018, 600, 1313]), ("E", [600, 1018, 875, 1313])];

fn load_jpeg(path: &str) -> Grey {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let bytes = std::fs::read(path).expect("the page's picture");
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(&bytes), options);
    let rgb = decoder.decode().expect("a JPEG");
    let (w, h) = decoder.dimensions().expect("its size");
    Grey::from_rgb(w as u32, h as u32, &rgb)
}

/// Page 57's boxes, read against a transcription kept outside the tree: `LIMONITER_PAPER_PAGE` is the page as a
/// JPEG, `LIMONITER_PAPER_TRUTH` a folder holding `truth-A.txt` and so on, one printed row a line.
#[test]
#[ignore]
fn page_57_reads_against_its_transcription() {
    let Ok(path) = std::env::var("LIMONITER_PAPER_PAGE") else {
        eprintln!("LIMONITER_PAPER_PAGE isn't set");
        return;
    };
    let truth_folder = std::env::var("LIMONITER_PAPER_TRUTH").ok();
    let page = load_jpeg(&path);
    let font = Font::spectrum();
    let only = std::env::var("LIMONITER_PAPER_BOX").ok();
    let (mut right, mut total, mut sure_wrong, mut unsure_right, mut unsure) = (0, 0, 0, 0, 0);
    for (name, rect) in PAGE_57_BOXES {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let started = std::time::Instant::now();
        let reading = read(&page.crop(rect), &font, Some(32));
        eprintln!("box {name}: {} rows, slant {:.2}°, cell {:.3} by {:.3}, {:?}", reading.lines.len(), reading.angle, reading.cell[0], reading.cell[1], started.elapsed());
        let truth: Option<Vec<String>> = truth_folder.as_ref().and_then(|f| std::fs::read_to_string(format!("{f}/truth-{name}.txt")).ok()).map(|t| t.lines().map(str::to_string).collect());
        let doubts = reading.lines.iter().flat_map(|l| &l.chars).filter(|c| c.sure < DOUBT).count();
        unsure += doubts;
        if std::env::var("LIMONITER_PAPER_SHOW").is_ok() || truth.is_none() {
            for line in &reading.lines {
                let marks: String = line.chars.iter().take(line.text.chars().count()).map(|c| if c.sure < DOUBT { '^' } else { ' ' }).collect();
                eprintln!("|{}|\n|{}|", line.text, marks.trim_end());
            }
        }
        let Some(truth) = truth else { continue };
        let result = score(&reading, &truth);
        eprintln!("box {name}: {} of {} right ({:.2}%), {} doubts, {} wrong but sure, {} right but doubted", result.right, result.total, 100.0 * result.right as f32 / result.total as f32, doubts, result.wrong_but_sure.len(), result.right_but_unsure);
        for wrong in &result.wrong {
            eprintln!("  {wrong}");
        }
        right += result.right;
        total += result.total;
        sure_wrong += result.wrong_but_sure.len();
        unsure_right += result.right_but_unsure;
    }
    if total > 0 {
        eprintln!("all: {right} of {total} right ({:.2}%), {unsure} doubts, {sure_wrong} wrong but sure, {unsure_right} right but doubted", 100.0 * right as f32 / total as f32);
    }
    // The same program typed in from the magazine by someone else, as a tape (`LIMONITER_PAPER_TAP`): each program
    // line read is compared with the tape's, spaces outside strings left out (the tape's typist spaced keywords
    // their own way). Where they differ the print may still be right: the typist fixed some things.
    let Ok(tap) = std::env::var("LIMONITER_PAPER_TAP") else { return };
    let listing = crate::basic::list_tap(&std::fs::read(tap).expect("the tape"));
    let squash = |text: &str| -> String {
        let mut quoted = false;
        text.chars().filter(|&c| {
            if c == '"' {
                quoted = !quoted;
            }
            quoted || c != ' '
        }).collect()
    };
    let tape: std::collections::HashMap<u32, String> = listing.lines.iter().filter_map(|l| Some((l.split_whitespace().next()?.parse().ok()?, squash(l)))).collect();
    let readings: Vec<Reading> = PAGE_57_BOXES.iter().filter(|(name, _)| only.as_deref().is_none_or(|o| o == *name)).map(|(_, rect)| read(&page.crop(*rect), &font, Some(32))).collect();
    let checked = crate::paper_check::check(&readings, Machine::Spectrum);
    let (mut same, mut lines) = (0, 0);
    for line in &checked.lines {
        let Some(number) = crate::paper_check::line_number(&line.text, Machine::Spectrum) else { continue };
        let Some(expected) = tape.get(&number) else {
            eprintln!("line {number} isn't on the tape");
            continue;
        };
        lines += 1;
        if squash(&line.text) == *expected {
            same += 1;
        } else {
            eprintln!("line {number} differs from the tape");
        }
    }
    eprintln!("tape: {same} of {lines} program lines read as the tape has them; {} doubts in all", checked.doubts.len());
}

/// A stand-in for the C64's character ROM, as its real one can't be shipped: the Spectrum's letters at the C64's
/// screen codes (letters at 1 to 26, digits and signs where ASCII has them), made-up graphics, and every
/// character reversed in the second half.
pub(crate) fn stand_in_chargen() -> Vec<u8> {
    let spectrum = Font::spectrum();
    let mut rng = Rng(99);
    let mut rom = vec![0u8; 4096];
    for code in 0..128usize {
        let ascii = match code {
            0..=31 => code + 64,
            32..=63 => code,
            _ => 0,
        };
        let bits: [u8; 8] = match ascii {
            0x5C => crate::zx_screen::glyph('£'),
            0x5E => crate::zx_screen::glyph('↑'),
            32..=127 => spectrum.glyphs.iter().find(|g| usize::from(g.code) == ascii).unwrap().bits,
            _ => std::array::from_fn(|_| rng.next() as u8),
        };
        for row in 0..8 {
            rom[code * 8 + row] = bits[row];
            rom[(code + 128) * 8 + row] = !bits[row];
        }
    }
    rom
}

#[test]
fn a_c64_listing_reads_forty_a_row_in_screen_codes() {
    let mut fonts = vec![("stand-in", Font::c64(&stand_in_chargen()).unwrap())];
    // VICE's own ROM, where it's installed.
    for path in ["/usr/share/vice/C64/chargen-901225-01.bin", "/usr/lib/vice/C64/chargen-901225-01.bin", "/root/emu/vice-src/vice-3.8/data/C64/chargen-901225-01.bin"] {
        if let Some(font) = std::fs::read(path).ok().and_then(|rom| Font::c64(&rom)) {
            fonts.push(("VICE's", font));
            break;
        }
    }
    let rows: Vec<String> = ["10 PRINT \"HELLO   WORLD\";", "20 FOR I=1 TO 40:POKE 53280,I:NEXT", "30 IF A$<>\"Y\" THEN GOTO 10", "40 DATA 1,2,3,£,↑,@,[,]", "50 END"]
        .iter()
        .map(|r| r.to_string())
        .collect();
    assert_eq!(Machine::ALL.map(Machine::name), ["ZX Spectrum", "Commodore 64"]);
    for (name, font) in fonts {
        assert_eq!(font.machine.columns(), 40);
        assert_eq!(font.glyphs[0].ch, ' ');
        assert!(font.glyphs.iter().any(|g| g.ch == 'A' && g.code == 1), "{name}: A is screen code 1");
        let how = Print { dot: [1.2, 1.3], blur: 0.5, noise: 4.0, ..Print::default() };
        let image = print(&rows.iter().map(|r| codes(r, &font)).collect::<Vec<_>>(), &font, 40, &how, 5);
        let reading = read(&image, &font, None);
        assert_eq!(reading.columns, 40, "{name}: the width from the machine");
        let texts: Vec<&str> = reading.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, rows, "{name}");
    }
}

/// Columns of short rows (a program that's all PLOT and DRAW) and big prints: the pitch comes from where the cells'
/// edges are, not from the glyphs' own strokes, and the slant from the columns as well as the rows.
#[test]
fn short_rows_and_big_prints_find_their_cells() {
    let font = Font::spectrum();
    let rows: Vec<String> = (0..30).map(|k| format!("{:>4} {} {},{}", 10 * (k + 1), if k % 3 == 0 { "PLOT" } else { "DRAW" }, (k * 37) % 200, (k * 23) % 90)).collect();
    let prints = [
        ("short rows, slanted", Print { dot: [1.1, 1.45], row_pitch: 9.2, angle: 0.4, noise: 5.0, ..Print::default() }),
        ("short rows, big dots", Print { dot: [1.55, 2.3], row_pitch: 8.6, noise: 5.0, ..Print::default() }),
    ];
    for (k, (name, how)) in prints.iter().enumerate() {
        let image = print(&rows.iter().map(|r| codes(r, &font)).collect::<Vec<_>>(), &font, 32, how, 30 + k as u64);
        let reading = read(&image, &font, None);
        assert_eq!(reading.columns, 32, "{name}: columns");
        let result = score(&reading, &rows);
        eprintln!("{name}: {} of {} right, slant {:.2}", result.right, result.total, reading.angle);
        assert!(result.right * 100 >= result.total * 98, "{name}: {} of {}", result.right, result.total);
    }
}

/// Ink at a box's top that isn't a row of the listing (the foot of a title, what's left of a ruled line) isn't read
/// as one.
#[test]
fn ink_above_the_text_that_the_font_cant_explain_isnt_a_row() {
    let font = Font::spectrum();
    let mut rng = Rng(77);
    let rows = listing(&mut rng, 12, 32);
    let mut image = print(&rows.iter().map(|r| codes(r, &font)).collect::<Vec<_>>(), &font, 32, &Print::default(), 77);
    // Ragged strokes in the margin above the text, as a title's feet are.
    let w = image.width as usize;
    for x in 12..w - 12 {
        for y in 0..(x * 7 % 6) {
            image.pixels[y * w + x] = 30;
        }
    }
    let reading = read(&image, &font, Some(32));
    assert_eq!(reading.lines.len(), rows.len(), "{:?}", reading.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>());
    let result = score(&reading, &rows);
    assert!(result.right * 100 >= result.total * 99, "{} of {}", result.right, result.total);
}

/// Where the cells' edges are: a profile of ink across cells eight wide, each with its ink in the middle six (most
/// in the middle four), gives eight among its peaks, with the edges' place.
#[test]
fn cell_edges_are_where_the_ink_is_least() {
    let profile: Vec<f32> = (0..400).map(|x| match (x + 3) % 8 { 0 | 7 => 0.0, 1 | 6 => 4.0, _ => 9.0 }).collect();
    let peaks = edge_peaks(&profile, 5, 394, 4.0, 30.0, 0.4, 4);
    assert!(!peaks.is_empty());
    assert!(peaks.iter().any(|p| (p.0 - 8.0).abs() < 0.1), "{peaks:?}");
    let (pitch, edge, _) = peaks.iter().copied().find(|p| (p.0 - 8.0).abs() < 0.1).expect("eight");
    assert!((pitch - 8.0).abs() < 0.1, "{pitch}");
    // An edge falls between x = 4 and x = 5 (where (x + 3) % 8 goes from 7 to 0).
    assert!(((edge - 4.5).rem_euclid(8.0)).min(8.0 - (edge - 4.5).rem_euclid(8.0)) < 1.0, "{edge}");
}

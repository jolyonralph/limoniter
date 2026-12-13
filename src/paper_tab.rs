//! The Paper tab's own state and work: a PDF's pages (drawn on worker threads), the boxes drawn round listings, what
//! was read from them and what the person made of it, the issue it comes from and its contents. Kept for each PDF in
//! Limoniter's data folder, so closing loses nothing. The drawing is `paper_screen`, the window's side (opening the
//! program, fetching a tape) `paper_host`.

use crate::catalogue::{self, Issue, Job, Source, TypeIn};
use crate::i18n::{tf, tr};
use crate::paper_ai::{self, IndexEntry, Tool};
use crate::paper_check::{self, Checked, Doubt};
use crate::paper_fix;
use crate::paper_prescan::{self, Block};
use crate::paper_read::{self, Font, Grey, Grid, Learnt, Machine, ReadChar, ReadLine, Reading};
use crate::pdf_read::PdfFile;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

// ---------- What's kept ----------

/// How a character was settled: as the reader read it, accepted by the person as it was, typed over by them, or
/// put right by the check of the machine's BASIC (`paper_fix`), which nobody has looked at yet.
pub const READ: u8 = 0;
pub const ACCEPTED: u8 = 1;
pub const FIXED: u8 = 2;
pub const CORRECTED: u8 = 3;
/// Read as it is, and the BASIC needs exactly that there (a keyword's letter, the space LIST prints after one): no
/// doubt, though nobody has looked at it yet.
pub const CONFIRMED: u8 = 4;

/// One character of a printed row: the character, how sure the reading was (0 to 100), the runner-up (`'\0'` when
/// there's none) and how it was settled. A character the BASIC's check put right keeps what the reader read in
/// place of the runner-up, and the reader's sureness of it.
pub type Cell = (char, u8, char, u8);

/// Whether the person has settled a character (accepted it, or typed it).
pub fn settled(how: u8) -> bool {
    how == ACCEPTED || how == FIXED
}

/// A printed row of a box.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Where the row is on its page, as fractions of the page: `[left, top, right, bottom]`.
    pub rect: [f32; 4],
    /// For each cell, the characters it could be, with how much worse each fitted in tenths (see
    /// `ReadChar::choices`), for the BASIC's check. None when the assistant read the row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Vec<(char, u8)>>,
}

impl Row {
    pub fn text(&self) -> String {
        self.cells.iter().map(|c| c.0).collect()
    }

    /// Replaces the row's text with what the person typed: characters that stay as they were keep how they were
    /// settled, the ones typed over become sure and fixed. Characters before and after what changed are kept as
    /// they are, so a letter put in or taken out doesn't lose the rest.
    pub fn edit(&mut self, new: &str) {
        let new: Vec<char> = new.chars().collect();
        let old = &self.cells;
        let prefix = old.iter().zip(&new).take_while(|(o, n)| o.0 == **n).count();
        let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(o, n)| o.0 == **n).count();
        let mut cells: Vec<Cell> = old[..prefix].to_vec();
        for &c in &new[prefix..new.len() - suffix] {
            cells.push((c, 100, '\0', FIXED));
        }
        cells.extend_from_slice(&old[old.len() - suffix..]);
        // The reader's choices stay with the cells they were for.
        if !self.choices.is_empty() {
            let choice = |k: usize| self.choices.get(k).cloned().unwrap_or_default();
            let mut choices: Vec<Vec<(char, u8)>> = (0..prefix).map(choice).collect();
            choices.extend(std::iter::repeat_n(Vec::new(), new.len() - suffix - prefix));
            choices.extend((old.len() - suffix..old.len()).map(choice));
            self.choices = choices;
        }
        self.cells = cells;
    }

    /// The row accepted as it is: every character not yet settled is, as it now stands.
    pub fn accept(&mut self) {
        for cell in &mut self.cells {
            if !settled(cell.3) {
                cell.3 = ACCEPTED;
            }
        }
    }

    /// The row's cells as the BASIC's check weighs them: what the reader read (not what a check made of it before),
    /// what else each could be, and which the person settled.
    pub fn fix_cells(&self) -> Vec<paper_fix::Cell> {
        let choices = |k: usize| self.choices.get(k).map(|list| list.iter().map(|&(ch, worse)| (ch, f32::from(worse) / 10.0)).collect()).unwrap_or_default();
        // The blank cells after the row's end, which the reader read too.
        let after = (self.cells.len()..self.choices.len()).map(|k| paper_fix::Cell { read: ' ', choices: choices(k), settled: false });
        self.cells
            .iter()
            .enumerate()
            .map(|(k, c)| paper_fix::Cell {
                read: if c.3 == CORRECTED { c.2 } else { c.0 },
                choices: choices(k),
                // What the person settled, and what came without the reader's evidence (the assistant's reading):
                // the BASIC's check would only be guessing there, and the checks point out what's wrong instead.
                settled: settled(c.3) || self.choices.get(k).is_none_or(Vec::is_empty),
            })
            .chain(after)
            .collect()
    }

    /// Takes in what the BASIC's check made of this row: characters it changed become `CORRECTED` (keeping what
    /// was read), characters a check changed before and this one didn't go back to what was read, and settled
    /// characters stay as they are.
    pub fn take_fixes(&mut self, fixed: &[char]) {
        for (k, &now) in fixed.iter().enumerate() {
            if k >= self.cells.len() {
                // Found in the blank cells after the row's end: nothing was read there, so it's a doubt too.
                self.cells.push(if now == ' ' { (' ', 100, '\0', READ) } else { (now, 0, ' ', CORRECTED) });
                continue;
            }
            let cell = self.cells[k];
            if settled(cell.3) {
                continue;
            }
            let read = if cell.3 == CORRECTED { cell.2 } else { cell.0 };
            if now != read {
                self.cells[k] = (now, cell.1, read, CORRECTED);
            } else if cell.3 == CORRECTED {
                let runner_up = self.choices.get(k).and_then(|list| list.iter().map(|c| c.0).find(|&c| c != read)).unwrap_or('\0');
                self.cells[k] = (read, cell.1, runner_up, READ);
            }
        }
        // A blank a check added after the row's end before, and this one didn't need, goes again.
        while self.cells.last().is_some_and(|c| c.0 == ' ' && (c.3 == READ || c.3 == CONFIRMED)) {
            self.cells.pop();
        }
    }
}

/// A box drawn round a listing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Box_ {
    pub page: usize,
    /// `[left, top, right, bottom]` as fractions of the page.
    pub rect: [f32; 4],
    pub title: String,
    pub rows: Vec<Row>,
    /// How many characters a printed row holds.
    pub columns: usize,
    /// "ours", "ai" or "both" once read.
    pub how: String,
    /// What the reader found (for learning from cells the person settles) and the pixels it read from.
    pub grid: Option<Grid>,
    pub crop: Option<[u32; 4]>,
    pub page_px: Option<[u32; 2]>,
    /// The assistant's rows, kept to show beside ours where they differ.
    pub ai_rows: Vec<String>,
    /// Where the two readings differ, with why: (row, column, why).
    pub notes: Vec<(usize, usize, String)>,
    /// The printer's glyphs have been learnt from this box already.
    pub learned: bool,
    /// What the BASIC's check changed, with why: (row, column, why).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixes: Vec<(usize, usize, String)>,
}

impl Box_ {
    pub fn new(page: usize, rect: [f32; 4]) -> Box_ {
        Box_ { page, rect, ..Box_::default() }
    }

    pub fn is_read(&self) -> bool {
        !self.rows.is_empty()
    }

    /// Every row's unsettled doubts have been looked at or settled.
    pub fn reviewed(&self) -> bool {
        self.is_read() && self.rows.iter().all(|r| r.cells.iter().all(|c| settled(c.3)))
    }

    /// The box as a reading, for the checks: each character's sureness is the reader's until the person settles it.
    pub fn reading(&self) -> Reading {
        let lines = self
            .rows
            .iter()
            .map(|row| {
                let chars: Vec<ReadChar> = row
                    .cells
                    .iter()
                    .map(|c| ReadChar {
                        ch: c.0,
                        sure: if settled(c.3) || c.3 == CONFIRMED { 1.0 } else { c.1 as f32 / 100.0 },
                        second: (c.2 != '\0' && c.3 != CORRECTED).then_some(c.2),
                        was: (c.3 == CORRECTED).then_some(c.2),
                        ..ReadChar::default()
                    })
                    .collect();
                ReadLine { text: row.text().trim_end().to_string(), chars, rect: [0.0; 4] }
            })
            .collect();
        Reading { lines, columns: self.columns.max(1), angle: 0.0, cell: [0.0; 2], grid: None }
    }
}

/// The issue the PDF is of, as the person confirmed it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueRef {
    pub source: String,
    pub id: i64,
    pub name: String,
}

/// Everything kept for a PDF.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Saved {
    pub version: u32,
    /// "spectrum" or "c64".
    pub machine: String,
    pub boxes: Vec<Box_>,
    /// What the reader learnt of this PDF's printer from cells the person settled.
    pub learnt: Vec<Learnt>,
    pub issue: Option<IssueRef>,
    /// Each page's listing-shaped blocks, once the prescan has been there.
    pub prescan: Vec<Option<Vec<Block>>>,
    pub index: Vec<IndexEntry>,
    pub indexed: Vec<usize>,
    /// The person has been told that the assistant uses their subscription, and went ahead.
    pub assistant_ok: bool,
    /// A printed page number plus this is the PDF page (from 1).
    pub folio: i32,
}

pub const VERSION: u32 = 1;

impl Saved {
    pub fn machine(&self) -> Machine {
        if self.machine == "c64" { Machine::C64 } else { Machine::Spectrum }
    }

    pub fn set_machine(&mut self, machine: Machine) {
        self.machine = if machine == Machine::C64 { "c64" } else { "spectrum" }.to_string();
    }
}

/// Where a PDF's state is kept: a file named for its place and size, in a `paper` folder of the data folder.
pub fn state_file(folder: &Path, pdf: &Path, size: u64) -> PathBuf {
    let key = format!("{}|{size}", pdf.to_string_lossy().to_lowercase());
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key.bytes() {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    folder.join("paper").join(format!("{hash:016x}.json"))
}

fn load_state(file: &Path) -> Saved {
    std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok()).filter(|s| s.version == VERSION).unwrap_or_else(|| Saved { version: VERSION, machine: "spectrum".into(), ..Saved::default() })
}

// ---------- Pages ----------

/// A page drawn at the scan's own resolution.
pub struct PageRaster {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub grey: Grey,
    pub scanned: bool,
}

/// The dpi a page is drawn at: the scan's own, within reason.
pub fn page_dpi(pdf: &PdfFile, page: usize) -> f32 {
    pdf.scan_dpi(page).unwrap_or(150.0).clamp(72.0, 400.0)
}

pub fn render_page(pdf: &PdfFile, page: usize) -> Result<PageRaster, String> {
    let dpi = page_dpi(pdf, page);
    let image = pdf.render(page, dpi)?;
    let grey = Grey::from_rgb(image.width, image.height, &image.rgb);
    Ok(PageRaster { width: image.width, height: image.height, rgb: image.rgb, grey, scanned: image.scanned })
}

/// The pixels of a box on a page of this size.
pub fn crop_of(rect: [f32; 4], width: u32, height: u32) -> [u32; 4] {
    let (w, h) = (width as f32, height as f32);
    let x0 = (rect[0].min(rect[2]) * w).round().max(0.0) as u32;
    let y0 = (rect[1].min(rect[3]) * h).round().max(0.0) as u32;
    let x1 = (rect[0].max(rect[2]) * w).round().min(w) as u32;
    let y1 = (rect[1].max(rect[3]) * h).round().min(h) as u32;
    [x0, y0, x1, y1]
}

/// The font for a machine, with what has been learnt of the printer's own glyphs beside it.
pub fn font_for(machine: Machine, learnt: &[Learnt], chargen: Option<&[u8]>) -> Result<Font, String> {
    let base = match machine {
        Machine::Spectrum => Font::spectrum(),
        Machine::C64 => chargen.and_then(Font::c64).ok_or_else(|| tr("Reading a Commodore 64 listing needs the shapes of its characters: put the 4096-byte character ROM (chargen) where the C64 converter looks for it.").to_string())?,
    };
    Ok(base.with_learnt(learnt))
}

/// What reading a box gave.
pub struct Done {
    pub rows: Vec<Row>,
    pub columns: usize,
    pub grid: Option<Grid>,
    pub crop: [u32; 4],
    pub page_px: [u32; 2],
}

/// Reads a box with our own reader.
pub fn read_ours(raster: &PageRaster, rect: [f32; 4], machine: Machine, learnt: &[Learnt], chargen: Option<&[u8]>) -> Result<Done, String> {
    let font = font_for(machine, learnt, chargen)?;
    let crop = crop_of(rect, raster.width, raster.height);
    let image = raster.grey.crop(crop);
    if image.width < 16 || image.height < 16 {
        return Err(tr("The box is too small to hold a listing.").to_string());
    }
    let reading = crate::paper_learn::read(&image, &font, machine);
    Ok(Done { rows: rows_of(&reading, crop, raster.width, raster.height), columns: reading.columns, grid: reading.grid, crop, page_px: [raster.width, raster.height] })
}

/// Reads boxes of the same print together: each on a thread of its own as `read_ours` does, then the printer's
/// glyphs learnt from all of them at once and each read again with them (`paper_learn::read_together`), as a
/// glyph seen a few times in each box is seen many times in all. Each raster is its box's page.
pub fn read_ours_together(boxes: &[(Arc<PageRaster>, [f32; 4])], machine: Machine, learnt: &[Learnt], chargen: Option<&[u8]>) -> Vec<Result<Done, String>> {
    let font = match font_for(machine, learnt, chargen) {
        Ok(font) => font,
        Err(why) => return boxes.iter().map(|_| Err(why.clone())).collect(),
    };
    let firsts: Vec<Result<(Grey, Reading, [u32; 4]), String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = boxes
            .iter()
            .map(|(raster, rect)| {
                let font = &font;
                scope.spawn(move || {
                    let crop = crop_of(*rect, raster.width, raster.height);
                    let image = raster.grey.crop(crop);
                    if image.width < 16 || image.height < 16 {
                        return Err(tr("The box is too small to hold a listing.").to_string());
                    }
                    let reading = crate::paper_learn::read(&image, font, machine);
                    Ok((image, reading, crop))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(tr("Reading the box went wrong.").to_string()))).collect()
    });
    let mut items: Vec<(Grey, Reading)> = Vec::new();
    let mut crops = Vec::new();
    for (image, reading, crop) in firsts.iter().flatten() {
        items.push((image.clone(), reading.clone()));
        crops.push(*crop);
    }
    for _ in 0..crate::paper_read::knob("pool-rounds", 1.0) as usize {
        crate::paper_learn::read_together(&mut items, &font, machine);
    }
    let mut again = items.into_iter().zip(crops);
    firsts
        .into_iter()
        .zip(boxes)
        .map(|(first, (raster, _))| {
            first.map(|_| {
                let ((_, reading), crop) = again.next().expect("a reading for each box read");
                Done { rows: rows_of(&reading, crop, raster.width, raster.height), columns: reading.columns, grid: reading.grid, crop, page_px: [raster.width, raster.height] }
            })
        })
        .collect()
}

/// A reading's rows, kept in fractions of the page.
pub fn rows_of(reading: &Reading, crop: [u32; 4], width: u32, height: u32) -> Vec<Row> {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    reading
        .lines
        .iter()
        .map(|line| {
            let rect = [(crop[0] as f32 + line.rect[0]) / w, (crop[1] as f32 + line.rect[1]) / h, (crop[0] as f32 + line.rect[2]) / w, (crop[1] as f32 + line.rect[3]) / h];
            // Cells up to the row's last printed character; the reading's own blank cells beyond aren't kept.
            let used = line.text.chars().count();
            let cells = line.chars.iter().take(used).map(|c| (c.ch, (c.sure.clamp(0.0, 1.0) * 100.0).round() as u8, c.second.filter(|s| *s != c.ch).unwrap_or('\0'), READ)).collect();
            // The choices of every cell, the blank ones after the row's end too: a colon printed too faintly to read
            // may be there.
            let choices = line.chars.iter().map(|c| c.choices.iter().map(|&(ch, worse)| (ch, (worse * 10.0).round().clamp(0.0, 255.0) as u8)).collect()).collect();
            Row { cells, rect, choices }
        })
        .collect()
}

/// An assistant's rows as a box's, spread evenly down the box (it can't say where each was). A character it marked
/// as unreadable is a `?` the person must settle.
pub fn rows_of_assistant(rows: &[String], rect: [f32; 4]) -> Vec<Row> {
    let n = rows.len().max(1) as f32;
    let height = rect[3] - rect[1];
    rows.iter()
        .enumerate()
        .map(|(i, text)| {
            let text = text.trim_end();
            let cells = text.chars().map(|c| if c == paper_ai::UNREADABLE { ('?', 0, '\0', READ) } else { (c, 100, '\0', READ) }).collect();
            Row { cells, rect: [rect[0], rect[1] + height * i as f32 / n, rect[2], rect[1] + height * (i + 1) as f32 / n], choices: Vec::new() }
        })
        .collect()
}

/// Puts the assistant's reading beside ours: rows where they differ get their differing characters doubted.
pub fn mark_differences(rows: &mut [Row], theirs: &[String]) -> Vec<(usize, usize, String)> {
    let ours: Vec<String> = rows.iter().map(|r| r.text()).collect();
    let mut notes = Vec::new();
    for doubt in paper_ai::doubts_between(&ours, theirs, 0) {
        if let Some(cell) = rows.get_mut(doubt.row).and_then(|r| r.cells.get_mut(doubt.column)) {
            cell.1 = cell.1.min(25);
        }
        notes.push((doubt.row, doubt.column, doubt.why));
    }
    notes
}

/// Puts right what the reader misread in boxes, in order, where the machine's BASIC says what it must be (see
/// `PaperTab::correct`): the boxes not read yet are left out.
pub fn correct_boxes(boxes: &mut [Box_], machine: Machine) {
    let read: Vec<usize> = (0..boxes.len()).filter(|&i| boxes[i].is_read()).collect();
    let Some(&first) = read.first() else {
        return;
    };
    let width = boxes[first].columns.max(1);
    let rows: Vec<Vec<paper_fix::Cell>> = read.iter().flat_map(|&i| boxes[i].rows.iter().map(Row::fix_cells)).collect();
    let corrected = paper_fix::correct(&rows, machine, width);
    let confirm = crate::paper_read::knob("confirm", 1.0) > 0.5;
    let mut k = 0;
    for &i in &read {
        let b = &mut boxes[i];
        let from = k;
        for row in &mut b.rows {
            row.take_fixes(&corrected.rows[k]);
            // What was read as it is where the BASIC needs exactly that is no doubt.
            for (c, cell) in row.cells.iter_mut().enumerate() {
                if cell.3 == READ || cell.3 == CONFIRMED {
                    let needed = confirm && corrected.whys.get(k).and_then(|w| w.get(c)).is_some_and(|why| matches!(why, paper_fix::Why::Keyword(_) | paper_fix::Why::Space));
                    cell.3 = if needed { CONFIRMED } else { READ };
                }
            }
            k += 1;
        }
        b.fixes = corrected.changes.iter().filter(|c| (from..k).contains(&c.row)).map(|c| (c.row - from, c.column, c.why.clone())).collect();
    }
}

/// The cells of a box a person has settled, as `(row, column, character)` (a row whose characters were put in or
/// taken out can't be placed on the grid, so it gives none), to learn the printer's glyphs from. Cells nobody
/// settled are never among them.
pub fn settled_cells(b: &Box_) -> Vec<(usize, usize, char)> {
    let Some(columns) = b.grid.as_ref().map(|_| b.columns) else {
        return Vec::new();
    };
    let mut cells = Vec::new();
    for (row, r) in b.rows.iter().enumerate() {
        if r.cells.len() > columns {
            continue;
        }
        for (column, c) in r.cells.iter().enumerate() {
            if settled(c.3) {
                cells.push((row, column, c.0));
            }
        }
    }
    cells
}

// ---------- The tab ----------

/// Which way the person reads a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    Ours,
    Assistant,
    Both,
}

/// Which part of the tab is in the middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Page,
    Review,
    Contents,
}

/// What the tab wants the window to do, which only it can.
pub enum Act {
    /// Open the checked program as a Spectrum or Commodore listing in a tab of its own.
    MakeProgram,
    SaveTape,
    /// Open a file (a fetched tape) in a tab.
    Open(PathBuf),
}

/// A box being drawn, moved or resized.
#[derive(Clone, Copy, Debug)]
pub enum Drag {
    New { from: egui::Pos2 },
    Move { index: usize, grab: [f32; 2] },
    Size { index: usize, corner: [bool; 2] },
    Pan,
}

enum Msg {
    Page(usize, Result<PageRaster, String>),
    Overview(usize, Option<egui::ColorImage>, Vec<Block>),
    Read(usize, Result<Done, String>),
}

/// What the assistant is set up as, told to the tab by the window each frame.
#[derive(Clone, Debug, Default)]
pub struct AiSetup {
    pub tool: Option<Tool>,
    pub line: String,
    pub installed: bool,
}

/// One of the assistant's runs in progress.
pub struct AiRun {
    pub what: AiWhat,
    pub job: Job<String>,
    pub folder: PathBuf,
}

pub enum AiWhat {
    /// A box read (with whether ours is read too, to compare).
    Box { index: usize, both: bool },
    Index(Vec<usize>),
    Cover,
}

/// The issue's contents as shown.
#[derive(Default)]
pub struct Contents {
    pub recognise: Option<Job<Option<Issue>>>,
    pub candidates: Vec<Issue>,
    pub find: Option<Job<Vec<Issue>>>,
    pub issue: Option<Issue>,
    pub issue_job: Option<Job<Option<Issue>>>,
    pub type_ins: Vec<TypeIn>,
    pub type_ins_job: Option<Job<Vec<TypeIn>>>,
    pub fetch: Option<(String, Job<PathBuf>)>,
    pub message: String,
    pub magazine: String,
    pub number: String,
    pub year: String,
    pub started: bool,
    /// Index with the assistant: asked about and the estimate shown.
    pub asking_index: bool,
    /// Batches of pages still to be indexed by the assistant.
    pub index_queue: Vec<Vec<usize>>,
}

/// How many pages go to the assistant in one run.
pub const PAGES_A_RUN: usize = 4;

pub struct PaperTab {
    pub path: PathBuf,
    pub name: String,
    pdf: Arc<PdfFile>,
    pub pages: usize,
    pub saved: Saved,
    state_file: Option<PathBuf>,
    pub dirty: bool,
    /// Counts changes to what's kept, so checks are made again only when it moves.
    pub version: u64,
    pub view: View,
    pub page: usize,
    /// How far the page is zoomed (1 fits its width) and where, in screen points, its top left is moved to.
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub selected: Option<usize>,
    pub drag: Option<Drag>,
    pub reader: Reader,
    pub ai: AiSetup,
    pub rasters: HashMap<usize, Arc<PageRaster>>,
    pub textures: HashMap<usize, egui::TextureHandle>,
    pub thumbs: HashMap<usize, egui::TextureHandle>,
    order: Vec<usize>,
    wanted: Vec<usize>,
    working: usize,
    overview_started: bool,
    /// How many pages the overview has done (a thumbnail, or a page that couldn't be drawn).
    overview_seen: usize,
    messages: (Sender<Msg>, Receiver<Msg>),
    pub reading: Vec<usize>,
    pub ai_runs: Vec<AiRun>,
    pub notice: String,
    pub contents: Contents,
    /// The review: the row the cursor is in, as (box, row), and a request to move to the next doubt.
    pub cursor: Option<(usize, usize)>,
    pub focus_row: bool,
    checked: Option<(u64, Arc<Checked>)>,
    /// Whether the assistant's cost has been agreed this session (asked before the first run).
    pub agree_ai: Option<(Reader, Vec<usize>)>,
    /// Whether the page view outlines the prescan's listing-shaped blocks.
    pub show_blocks: bool,

    pub last_learn: Option<String>,
    /// The C64's character ROM, when the machine is the C64 and it has been found.
    pub chargen: Option<Arc<Vec<u8>>>,
    /// A file fetched for the window to open.
    pub pending_open: Option<PathBuf>,
    /// Every box is to be read at the next chance (asked for by a screenshot step, which has no window to hand).
    pub read_all_requested: bool,
    /// Sources to use instead of the catalogue's own: for tests, which never touch the person's ZXDB or the web.
    pub sources: Option<Vec<Arc<dyn Source>>>,
}

impl PaperTab {
    /// Opens a PDF. `folder` is where its state is kept (the data folder), or none to keep nothing.
    pub fn open(path: &Path, folder: Option<&Path>) -> Result<PaperTab, String> {
        let bytes = std::fs::read(path).map_err(|e| tf!("Couldn't read {}: {e}", path.display()))?;
        let size = bytes.len() as u64;
        let pdf = PdfFile::open(bytes)?;
        let pages = pdf.page_count();
        let state_file = folder.map(|f| state_file(f, path, size));
        let mut saved = state_file.as_deref().map(load_state).unwrap_or_else(|| Saved { version: VERSION, machine: "spectrum".into(), ..Saved::default() });
        saved.prescan.resize(pages, None);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if saved.boxes.is_empty()
            && saved.machine == "spectrum"
            && let Some(machine) = guess_machine(&name)
        {
            saved.set_machine(machine);
        }
        let mut tab = PaperTab {
            path: path.to_path_buf(),
            name,
            pdf: Arc::new(pdf),
            pages,
            saved,
            state_file,
            dirty: false,
            version: 1,
            view: View::Page,
            page: 0,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            selected: None,
            drag: None,
            reader: Reader::Ours,
            ai: AiSetup::default(),
            rasters: HashMap::new(),
            textures: HashMap::new(),
            thumbs: HashMap::new(),
            order: Vec::new(),
            wanted: Vec::new(),
            working: 0,
            overview_started: false,
            overview_seen: 0,
            messages: channel(),
            reading: Vec::new(),
            ai_runs: Vec::new(),
            notice: String::new(),
            contents: Contents::default(),
            cursor: None,
            focus_row: false,
            checked: None,
            agree_ai: None,
            show_blocks: true,
            last_learn: None,
            chargen: None,
            pending_open: None,
            read_all_requested: false,
            sources: None,
        };
        if !tab.saved.boxes.is_empty() {
            tab.selected = Some(0);
        }
        Ok(tab)
    }

    pub fn machine(&self) -> Machine {
        self.saved.machine()
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        self.version += 1;
    }

    /// Keeps what's kept, if anything changed.
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(file) = &self.state_file else {
            return;
        };
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_vec(&self.saved) {
            let temp = file.with_extension("tmp");
            if std::fs::write(&temp, text).is_ok() && std::fs::rename(&temp, file).is_err() {
                let _ = std::fs::remove_file(&temp);
            }
        }
        self.dirty = false;
    }

    // ----- pages -----

    /// Asks for a page's full picture (drawn on a worker), keeping the few most recently wanted.
    pub fn want(&mut self, page: usize) {
        if page >= self.pages {
            return;
        }
        self.order.retain(|p| *p != page);
        self.order.push(page);
        while self.order.len() > 6 {
            let old = self.order.remove(0);
            self.rasters.remove(&old);
            self.textures.remove(&old);
        }
        if !self.rasters.contains_key(&page) && !self.wanted.contains(&page) {
            self.wanted.push(page);
        }
    }

    pub fn raster(&self, page: usize) -> Option<Arc<PageRaster>> {
        self.rasters.get(&page).cloned()
    }

    /// Starts the work that's waiting (a few pages at once at most), and takes in what's finished. Call each frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.messages.1.try_recv() {
            match message {
                Msg::Page(page, result) => {
                    self.working = self.working.saturating_sub(1);
                    self.wanted.retain(|p| *p != page);
                    match result {
                        Ok(raster) => {
                            self.rasters.insert(page, Arc::new(raster));
                        }
                        Err(why) => self.notice = why,
                    }
                }
                Msg::Overview(page, thumb, blocks) => {
                    self.overview_seen += 1;
                    if let Some(image) = thumb {
                        self.thumbs.insert(page, ctx.load_texture(format!("paper-thumb-{page}"), image, egui::TextureOptions::LINEAR));
                    }
                    if self.saved.prescan.get(page).is_some_and(|p| p.is_none()) {
                        self.saved.prescan[page] = Some(blocks);
                        self.dirty = true;
                    }
                }
                Msg::Read(index, result) => {
                    self.reading.retain(|r| *r != index);
                    match result {
                        Ok(done) => self.take_reading(index, done, "ours"),
                        Err(why) => self.notice = why,
                    }
                }
            }
        }
        // A page picture at a time (a few at once), the one in front first.
        while self.working < 2 {
            let Some(page) = self.wanted.iter().rev().copied().find(|p| !self.rasters.contains_key(p)) else {
                break;
            };
            self.wanted.retain(|p| *p != page);
            self.working += 1;
            let (pdf, send, ctx) = (self.pdf.clone(), self.messages.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = render_page(&pdf, page);
                let _ = send.send(Msg::Page(page, result));
                ctx.request_repaint();
            });
        }
        if std::mem::take(&mut self.read_all_requested) {
            let all: Vec<usize> = (0..self.saved.boxes.len()).collect();
            self.read_boxes(&all, ctx);
        }
        if !self.overview_started {
            self.overview_started = true;
            self.start_overview(ctx);
        }
        self.poll_ai(ctx);
        self.poll_issue(ctx);
        if self.working > 0 || !self.reading.is_empty() || !self.ai_runs.is_empty() || self.overview_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        if self.dirty {
            self.save();
        }
    }

    fn overview_busy(&self) -> bool {
        self.overview_started && self.overview_seen < self.pages
    }

    /// Whether anything is being drawn, read or looked up in the background: a picture of the tab waits for it.
    pub fn busy(&self) -> bool {
        let c = &self.contents;
        self.working > 0 || self.read_all_requested || !self.wanted.is_empty() || !self.reading.is_empty() || !self.ai_runs.is_empty() || self.overview_busy() || c.recognise.is_some() || c.find.is_some() || c.issue_job.is_some() || c.type_ins_job.is_some() || c.fetch.is_some()
    }

    /// Thumbnails and the prescan: one worker goes through every page, scaled down, in order.
    fn start_overview(&self, ctx: &egui::Context) {
        let (pdf, send, ctx) = (self.pdf.clone(), self.messages.0.clone(), ctx.clone());
        let have: Vec<bool> = self.saved.prescan.iter().map(|p| p.is_some()).collect();
        let start = self.page;
        std::thread::spawn(move || {
            let pages = pdf.page_count();
            // From the page in front outwards, so what's looked at first is drawn first.
            let mut order: Vec<usize> = (0..pages).collect();
            order.sort_by_key(|p| p.abs_diff(start));
            for page in order {
                let (width_pt, _) = pdf.page_size(page);
                let dpi = (paper_prescan::WIDTH * 72.0 / width_pt.max(1.0)).clamp(20.0, 150.0);
                let Ok(image) = pdf.render(page, dpi) else {
                    let _ = send.send(Msg::Overview(page, None, Vec::new()));
                    continue;
                };
                let grey = Grey::from_rgb(image.width, image.height, &image.rgb);
                let blocks = if have.get(page).copied().unwrap_or(false) || !image.scanned { Vec::new() } else { paper_prescan::prescan(&grey) };
                let thumb = paper_ai::scale(&grey, THUMB_WIDTH / grey.width.max(1) as f32);
                let rgb: Vec<u8> = thumb.pixels.iter().flat_map(|&p| [p, p, p]).collect();
                let color = egui::ColorImage::from_rgb([thumb.width as usize, thumb.height as usize], &rgb);
                if send.send(Msg::Overview(page, Some(color), blocks)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }

    // ----- boxes -----

    pub fn add_box(&mut self, page: usize, rect: [f32; 4]) -> usize {
        self.saved.boxes.push(Box_::new(page, rect));
        self.changed();
        self.saved.boxes.len() - 1
    }

    pub fn remove_box(&mut self, index: usize) {
        if index < self.saved.boxes.len() {
            self.saved.boxes.remove(index);
            self.selected = if self.saved.boxes.is_empty() { None } else { Some(index.min(self.saved.boxes.len() - 1)) };
            self.reading.clear();
            self.cursor = None;
            self.changed();
        }
    }

    /// Moves a box in the order boxes are read and joined in.
    pub fn move_box(&mut self, from: usize, to: usize) {
        if from < self.saved.boxes.len() && to < self.saved.boxes.len() && from != to {
            let b = self.saved.boxes.remove(from);
            self.saved.boxes.insert(to, b);
            self.selected = Some(to);
            self.cursor = None;
            self.changed();
        }
    }

    /// Cuts a box into columns, side by side, left to right; each keeps the page, and the first takes the box's place
    /// in the order.
    pub fn split_box(&mut self, index: usize, columns: usize) {
        let Some(b) = self.saved.boxes.get(index).cloned() else {
            return;
        };
        if !(2..=6).contains(&columns) {
            return;
        }
        let width = b.rect[2] - b.rect[0];
        let parts: Vec<Box_> = (0..columns)
            .map(|c| Box_::new(b.page, [b.rect[0] + width * c as f32 / columns as f32, b.rect[1], b.rect[0] + width * (c + 1) as f32 / columns as f32, b.rect[3]]))
            .map(|mut p| {
                p.title = b.title.clone();
                p
            })
            .collect();
        self.saved.boxes.splice(index..=index, parts);
        self.selected = Some(index);
        self.cursor = None;
        self.changed();
    }

    // ----- reading -----

    /// Starts reading boxes (those not already being read). Several at once are read together, so the printer's
    /// glyphs are learnt from all of them (`read_ours_together`); they come back together.
    pub fn read_boxes(&mut self, which: &[usize], ctx: &egui::Context) {
        let machine = self.machine();
        let together: Vec<usize> = which.iter().copied().filter(|i| self.saved.boxes.get(*i).is_some() && !self.reading.contains(i)).collect();
        if together.len() > 1 && crate::paper_read::knob("pool", 1.0) > 0.5 {
            self.reading.extend(&together);
            let jobs: Vec<(usize, usize, [f32; 4], Option<Arc<PageRaster>>)> = together.iter().map(|&i| (i, self.saved.boxes[i].page, self.saved.boxes[i].rect, self.rasters.get(&self.saved.boxes[i].page).cloned())).collect();
            let (pdf, send, ctx) = (self.pdf.clone(), self.messages.0.clone(), ctx.clone());
            let learnt = self.saved.learnt.clone();
            let chargen = self.chargen.clone();
            std::thread::spawn(move || {
                // Each page drawn once.
                let mut pages: HashMap<usize, Result<Arc<PageRaster>, String>> = HashMap::new();
                for (_, page, _, cached) in &jobs {
                    pages.entry(*page).or_insert_with(|| match cached {
                        Some(raster) => Ok(raster.clone()),
                        None => render_page(&pdf, *page).map(Arc::new),
                    });
                }
                let ready: Vec<(usize, Arc<PageRaster>, [f32; 4])> = jobs.iter().filter_map(|(i, page, rect, _)| pages.get(page).and_then(|r| r.as_ref().ok()).map(|r| (*i, r.clone(), *rect))).collect();
                for (i, page, _, _) in &jobs {
                    if let Some(Err(why)) = pages.get(page) {
                        let _ = send.send(Msg::Read(*i, Err(why.clone())));
                    }
                }
                let boxes: Vec<(Arc<PageRaster>, [f32; 4])> = ready.iter().map(|(_, r, rect)| (r.clone(), *rect)).collect();
                let results = read_ours_together(&boxes, machine, &learnt, chargen.as_deref().map(Vec::as_slice));
                for ((i, _, _), result) in ready.iter().zip(results) {
                    let _ = send.send(Msg::Read(*i, result));
                }
                ctx.request_repaint();
            });
            return;
        }
        for &index in which {
            let Some(b) = self.saved.boxes.get(index) else {
                continue;
            };
            if self.reading.contains(&index) {
                continue;
            }
            self.reading.push(index);
            let (page, rect) = (b.page, b.rect);
            let (pdf, send, ctx) = (self.pdf.clone(), self.messages.0.clone(), ctx.clone());
            let learnt = self.saved.learnt.clone();
            let chargen = self.chargen.clone();
            let cached = self.rasters.get(&page).cloned();
            std::thread::spawn(move || {
                let result = match cached {
                    Some(raster) => read_ours(&raster, rect, machine, &learnt, chargen.as_deref().map(Vec::as_slice)),
                    None => render_page(&pdf, page).and_then(|raster| read_ours(&raster, rect, machine, &learnt, chargen.as_deref().map(Vec::as_slice))),
                };
                let _ = send.send(Msg::Read(index, result));
                ctx.request_repaint();
            });
        }
    }

    /// What reading a box gave: its rows replace what was there, unless the assistant's reading came first and this
    /// is ours to put beside it.
    fn take_reading(&mut self, index: usize, done: Done, how: &str) {
        let Some(b) = self.saved.boxes.get_mut(index) else {
            return;
        };
        let theirs = std::mem::take(&mut b.ai_rows);
        b.rows = done.rows;
        b.columns = done.columns;
        b.grid = done.grid;
        b.crop = Some(done.crop);
        b.page_px = Some(done.page_px);
        b.how = how.to_string();
        b.notes.clear();
        b.learned = false;
        if !theirs.is_empty() {
            b.notes = mark_differences(&mut b.rows, &theirs);
            b.ai_rows = theirs;
            b.how = "both".to_string();
        }
        // Once every box asked for has come back: a line can run on from one box into the next.
        if self.reading.is_empty() {
            self.correct();
        }
        self.changed();
    }

    /// Puts right what the reader misread where the machine's BASIC says what it must be, over every box read, in
    /// order (a line can run on from one box into the next). What the person settled is kept, and weighed as the
    /// text it is; a character a check changed before is weighed again from what the reader read.
    pub fn correct(&mut self) {
        let machine = self.machine();
        correct_boxes(&mut self.saved.boxes, machine);
    }

    /// Learns the printer's glyphs from the cells the person has settled in this box, and reads the boxes not yet
    /// reviewed again with them. Returns what happened, in words.
    pub fn relearn(&mut self, index: usize, ctx: &egui::Context) -> Option<String> {
        let machine = self.machine();
        let b = self.saved.boxes.get(index)?;
        let (Some(crop), Some(page_px), Some(_)) = (b.crop, b.page_px, b.grid.as_ref()) else {
            return None;
        };
        let cells = settled_cells(b);
        if cells.len() < 8 {
            return None;
        }
        let raster = self.rasters.get(&b.page)?.clone();
        if [raster.width, raster.height] != page_px {
            return None;
        }
        let base = font_for(machine, &[], self.chargen.as_deref().map(Vec::as_slice)).ok()?;
        let image = raster.grey.crop(crop);
        let reading = Reading { grid: b.grid.clone(), ..Reading::default() };
        let learnt = paper_read::learn(&image, &reading, &base, &cells);
        let characters = learnt.len();
        paper_read::merge_learnt(&mut self.saved.learnt, learnt);
        self.saved.boxes[index].learned = true;
        let again: Vec<usize> = (0..self.saved.boxes.len()).filter(|&i| i != index && self.saved.boxes[i].is_read() && !self.saved.boxes[i].reviewed() && !self.reading.contains(&i)).collect();
        // Boxes already looked at are left as they are; the others are read again with the new glyphs.
        let count = again.len();
        for &i in &again {
            self.saved.boxes[i].learned = false;
        }
        self.read_boxes(&again, ctx);
        self.changed();
        let said = tf!("Learnt {characters} characters from {} cells you settled; {count} other box(es) are being read again with them.", cells.len());
        self.last_learn = Some(said.clone());
        Some(said)
    }

    // ----- the assistant -----

    /// Whether the assistant can be used: its command is there. Says why not otherwise.
    pub fn assistant_ready(&mut self) -> Option<Tool> {
        match (self.ai.tool, self.ai.installed) {
            (Some(tool), true) => Some(tool),
            (Some(tool), false) => {
                self.notice = tf!("{} isn't installed, so it can't read for you. It can be set up from the code assistant's panel.", tool.name());
                None
            }
            _ => {
                self.notice = tr("There's no assistant set up to read with.").to_string();
                None
            }
        }
    }

    /// Reads a box through the assistant, and, with `both`, ours too, to compare.
    pub fn read_with_assistant(&mut self, index: usize, both: bool, ctx: &egui::Context) {
        let Some(tool) = self.assistant_ready() else {
            return;
        };
        if self.ai_runs.iter().any(|r| matches!(r.what, AiWhat::Box { index: i, .. } if i == index)) {
            return;
        }
        let Some(b) = self.saved.boxes.get(index) else {
            return;
        };
        let (page, rect, machine) = (b.page, b.rect, self.machine());
        let columns = if b.columns > 0 { b.columns } else { machine.columns() };
        let Some(raster) = self.rasters.get(&page).cloned() else {
            self.want(page);
            self.notice = tr("The page is still being drawn; try again in a moment.").to_string();
            return;
        };
        let crop = raster.grey.crop(crop_of(rect, raster.width, raster.height));
        let started = paper_ai::box_picture(&crop).and_then(|png| {
            let folder = paper_ai::work_folder()?;
            let picture = folder.join("box.png");
            std::fs::write(&picture, png).map_err(|e| tf!("Couldn't save the picture: {e}"))?;
            Ok((folder, picture))
        });
        match started {
            Ok((folder, picture)) => {
                let prompt = paper_ai::listing_prompt(machine, &picture, columns);
                let ctx2 = ctx.clone();
                let job = paper_ai::run(tool, self.ai.line.clone(), folder.clone(), Some(picture), prompt, move || ctx2.request_repaint());
                self.ai_runs.push(AiRun { what: AiWhat::Box { index, both }, job, folder });
                if both {
                    self.read_boxes(&[index], ctx);
                }
            }
            Err(why) => self.notice = why,
        }
    }

    fn poll_ai(&mut self, ctx: &egui::Context) {
        let mut finished = Vec::new();
        for (i, run) in self.ai_runs.iter().enumerate() {
            if let Some(result) = run.job.result() {
                finished.push((i, result));
            }
        }
        for (i, result) in finished.into_iter().rev() {
            let run = self.ai_runs.remove(i);
            let _ = std::fs::remove_dir_all(&run.folder);
            match (run.what, result) {
                (_, Err(why)) => self.notice = why,
                (AiWhat::Box { index, both }, Ok(reply)) => self.take_assistant(index, both, &reply),
                (AiWhat::Index(pages), Ok(reply)) => {
                    self.start_next_index(ctx);
                    let found = paper_ai::index_from_reply(&reply);
                    self.saved.index.retain(|e| !pages.contains(&e.page));
                    self.saved.index.extend(found);
                    self.saved.indexed.extend(pages);
                    self.saved.indexed.sort_unstable();
                    self.saved.indexed.dedup();
                    self.changed();
                }
                (AiWhat::Cover, Ok(reply)) => self.take_cover(&reply, ctx),
            }
        }
    }

    /// The pages the assistant would index: those the prescan found listing-shaped blocks on, not indexed yet.
    pub fn pages_to_index(&self) -> Vec<usize> {
        (0..self.pages).filter(|p| self.saved.prescan.get(*p).and_then(|b| b.as_ref()).is_some_and(|b| !b.is_empty()) && !self.saved.indexed.contains(p)).collect()
    }

    /// What indexing would cost, in words, to show before the first run.
    pub fn index_estimate(&self) -> String {
        let pages = self.pages_to_index().len();
        let runs = pages.div_ceil(PAGES_A_RUN);
        tf!("{} ({runs} run(s) of up to {PAGES_A_RUN} pages)", paper_ai::estimate(pages, pages * 6))
    }

    /// Indexes the pages the prescan marked, a few at a time, through the assistant.
    pub fn index_with_assistant(&mut self, ctx: &egui::Context) {
        if self.assistant_ready().is_none() {
            return;
        }
        self.contents.index_queue = self.pages_to_index().chunks(PAGES_A_RUN).map(<[usize]>::to_vec).collect();
        self.contents.index_queue.reverse();
        self.contents.asking_index = false;
        self.start_next_index(ctx);
    }

    fn start_next_index(&mut self, ctx: &egui::Context) {
        if self.ai_runs.iter().any(|r| matches!(r.what, AiWhat::Index(_))) {
            return;
        }
        let Some(pages) = self.contents.index_queue.pop() else {
            return;
        };
        let Some(tool) = self.ai.tool else {
            return;
        };
        let (pdf, line) = (self.pdf.clone(), self.ai.line.clone());
        let blocks: Vec<(usize, usize)> = pages.iter().map(|&p| (p, self.saved.prescan[p].as_ref().map_or(0, |b| b.len()))).collect();
        let folder = match paper_ai::work_folder() {
            Ok(f) => f,
            Err(why) => {
                self.notice = why;
                return;
            }
        };
        let (work, ctx2, shown) = (folder.clone(), ctx.clone(), pages.clone());
        let job = Job::start("paper-index", move |progress| {
            let mut pictures = Vec::new();
            for (page, count) in blocks {
                let dpi = (paper_ai::INDEX_HEIGHT * 72.0 / pdf.page_size(page).1.max(1.0)).clamp(30.0, 200.0);
                let image = pdf.render(page, dpi)?;
                let png = paper_ai::page_picture(&Grey::from_rgb(image.width, image.height, &image.rgb))?;
                let path = work.join(format!("page-{}.png", page + 1));
                std::fs::write(&path, png).map_err(|e| e.to_string())?;
                pictures.push((page + 1, path, count));
            }
            let prompt = paper_ai::index_prompt(&pictures);
            let first = pictures.first().map(|p| p.1.clone());
            let reply = paper_ai::run_blocking(tool, &line, &work, first.as_deref(), prompt, progress);
            ctx2.request_repaint();
            reply
        });
        self.ai_runs.push(AiRun { what: AiWhat::Index(shown), job, folder });
    }

    /// The listing blocks to show in the contents: each page's prescan blocks with what the index named them.
    pub fn listed_blocks(&self) -> Vec<(usize, usize, Option<IndexEntry>)> {
        let mut out = Vec::new();
        for (page, blocks) in self.saved.prescan.iter().enumerate() {
            let Some(blocks) = blocks else { continue };
            for block in 0..blocks.len() {
                let entry = self.saved.index.iter().find(|e| e.page == page + 1 && e.block == block + 1).cloned();
                out.push((page, block, entry));
            }
        }
        out
    }

    /// The boxes of one listing: the block it starts at (following what it continues back to the first) and every
    /// block that carries on from it, in order. Boxes are drawn from the prescan's blocks and read.
    pub fn load_listing(&mut self, page: usize, block: usize, ctx: &egui::Context) {
        let mut chain = vec![(page + 1, block + 1)];
        // Back to where it starts.
        while let Some(back) = self.saved.index.iter().find(|e| (e.page, e.block) == chain[0]).and_then(|e| e.continues) {
            if chain.contains(&back) || chain.len() > 40 {
                break;
            }
            chain.insert(0, back);
        }
        // And on to what carries on from it.
        while let Some(next) = self.saved.index.iter().find(|e| e.continues == chain.last().copied()).map(|e| (e.page, e.block)) {
            if chain.contains(&next) || chain.len() > 40 {
                break;
            }
            chain.push(next);
        }
        let title = self.saved.index.iter().find(|e| (e.page, e.block) == chain[0]).map(|e| e.title.clone()).unwrap_or_default();
        let mut made = Vec::new();
        for (p, b) in chain {
            if let Some(index) = self.box_from_block(p - 1, b - 1, &title) {
                made.push(index);
            }
        }
        if let (Some(&first), Some(b)) = (made.first(), made.first().and_then(|i| self.saved.boxes.get(*i))) {
            self.selected = Some(first);
            self.page = b.page;
            self.want(b.page);
        }
        for &i in &made {
            let page = self.saved.boxes[i].page;
            self.want(page);
        }
        self.read_boxes(&made, ctx);
        self.view = View::Review;
    }

    fn take_assistant(&mut self, index: usize, both: bool, reply: &str) {
        let rows = paper_ai::rows_from_reply(reply);
        if rows.is_empty() {
            self.notice = tr("The assistant sent no rows.").to_string();
            return;
        }
        let width = self.saved.machine().columns();
        let page_px = self.saved.boxes.get(index).and_then(|b| self.rasters.get(&b.page)).map(|r| [r.width, r.height]);
        let Some(b) = self.saved.boxes.get_mut(index) else {
            return;
        };
        if both {
            // Ours may be there already (then the two are put side by side now) or still being read (then it will).
            if b.is_read() && b.how != "ai" {
                b.notes = mark_differences(&mut b.rows, &rows);
                b.how = "both".into();
            }
            b.ai_rows = rows;
        } else {
            b.rows = rows_of_assistant(&rows, b.rect);
            b.columns = b.columns.max(width);
            b.grid = None;
            b.crop = None;
            b.page_px = page_px;
            b.how = "ai".into();
            b.ai_rows.clear();
            b.notes.clear();
        }
        if self.reading.is_empty() {
            self.correct();
        }
        self.changed();
    }

    // ----- checks -----

    /// The boxes' rows joined into program lines and checked, with every doubt; made again only when something
    /// changed.
    pub fn checked(&mut self) -> Arc<Checked> {
        if let Some((version, checked)) = &self.checked
            && *version == self.version
        {
            return checked.clone();
        }
        let readings: Vec<Reading> = self.saved.boxes.iter().filter(|b| b.is_read()).map(|b| b.reading()).collect();
        let checked = Arc::new(paper_check::check(&readings, self.machine()));
        self.checked = Some((self.version, checked.clone()));
        checked
    }

    /// The doubts, as (box, row, column, why), in reading order; a character the person has settled is no doubt
    /// (but a line that doesn't tokenise still is).
    pub fn doubts(&mut self) -> Vec<(usize, usize, usize, String)> {
        let checked = self.checked();
        let indexes: Vec<usize> = (0..self.saved.boxes.len()).filter(|&i| self.saved.boxes[i].is_read()).collect();
        let mut out: Vec<(usize, usize, usize, String)> = checked
            .doubts
            .iter()
            .filter_map(|d: &Doubt| {
                let box_index = *indexes.get(d.part)?;
                Some((box_index, d.row, d.column, d.why.clone()))
            })
            .collect();
        out.sort_by_key(|d| (d.0, d.1, d.2));
        out
    }

    /// The program as text, one line for each program line, when every box has been read.
    pub fn program_text(&mut self) -> String {
        self.checked().text()
    }

    // ----- the contents -----

    pub fn source(&self) -> Option<Arc<dyn Source>> {
        self.sources.as_deref().unwrap_or_else(|| catalogue::all()).iter().find(|s| s.installed()).cloned()
    }

    /// Starts working out which issue this is (the PDF's checksum against what's remembered), and, if one was
    /// confirmed before, fetches it.
    pub fn start_issue(&mut self, ctx: &egui::Context) {
        if self.contents.started {
            return;
        }
        self.contents.started = true;
        let Some(source) = self.source() else {
            self.contents.message = tr("ZXDB isn't on this computer yet, so the issue's listings can't be looked up. It can be fetched from its panel.").to_string();
            return;
        };
        if let Some(issue) = self.saved.issue.clone() {
            self.fetch_issue(&source, issue.id, ctx);
            return;
        }
        let path = self.path.clone();
        let ctx = ctx.clone();
        self.contents.recognise = Some(Job::start("paper-recognise", move |_| {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let found = source.recognise_issue(&bytes);
            ctx.request_repaint();
            found
        }));
    }

    fn fetch_issue(&mut self, source: &Arc<dyn Source>, id: i64, ctx: &egui::Context) {
        let (source, ctx) = (source.clone(), ctx.clone());
        self.contents.issue_job = Some(Job::start("paper-issue", move |_| {
            let issue = source.issue(id);
            ctx.request_repaint();
            issue
        }));
    }

    /// The person confirmed this issue: remembered with the PDF's checksum, and its type-ins fetched.
    pub fn confirm_issue(&mut self, issue: Issue, ctx: &egui::Context) {
        let Some(source) = self.source() else {
            return;
        };
        self.saved.issue = Some(IssueRef { source: issue.source.to_string(), id: issue.id, name: issue_name(&issue) });
        self.changed();
        let (path, id, remember) = (self.path.clone(), issue.id, source.clone());
        std::thread::spawn(move || {
            if let Ok(bytes) = std::fs::read(&path) {
                let _ = remember.remember_issue(&bytes, id);
            }
        });
        self.contents.candidates.clear();
        self.set_issue(issue, ctx);
    }

    fn set_issue(&mut self, issue: Issue, ctx: &egui::Context) {
        let Some(source) = self.source() else {
            return;
        };
        let (id, ctx) = (issue.id, ctx.clone());
        self.contents.issue = Some(issue);
        self.contents.type_ins_job = Some(Job::start("paper-type-ins", move |_| {
            let found = source.type_ins(id);
            ctx.request_repaint();
            found
        }));
    }

    pub fn forget_issue(&mut self) {
        self.saved.issue = None;
        self.contents.issue = None;
        self.contents.type_ins.clear();
        self.contents.candidates.clear();
        self.changed();
    }

    /// Looks for issues by the magazine's name, number and year as typed.
    pub fn search_issue(&mut self, ctx: &egui::Context) {
        let Some(source) = self.source() else {
            return;
        };
        let (name, number, year) = (self.contents.magazine.trim().to_string(), self.contents.number.trim().parse::<i32>().ok(), self.contents.year.trim().parse::<i32>().ok());
        if name.is_empty() {
            return;
        }
        let ctx = ctx.clone();
        self.contents.find = Some(Job::start("paper-find-issue", move |_| {
            let found = source.find_issue(&name, number, year, None);
            ctx.request_repaint();
            found
        }));
    }

    /// Asks the assistant to read page one (or the cover page given) for the magazine's name and number.
    pub fn read_cover_with_assistant(&mut self, ctx: &egui::Context) {
        let Some(tool) = self.assistant_ready() else {
            return;
        };
        let Some(raster) = self.rasters.get(&0).cloned() else {
            self.want(0);
            self.notice = tr("The cover is still being drawn; try again in a moment.").to_string();
            return;
        };
        let small = paper_ai::page_picture(&raster.grey).and_then(|png| {
            let folder = paper_ai::work_folder()?;
            let picture = folder.join("cover.png");
            std::fs::write(&picture, png).map_err(|e| tf!("Couldn't save the picture: {e}"))?;
            Ok((folder, picture))
        });
        match small {
            Ok((folder, picture)) => {
                let prompt = paper_ai::cover_prompt(&picture);
                let ctx2 = ctx.clone();
                let job = paper_ai::run(tool, self.ai.line.clone(), folder.clone(), Some(picture), prompt, move || ctx2.request_repaint());
                self.ai_runs.push(AiRun { what: AiWhat::Cover, job, folder });
            }
            Err(why) => self.notice = why,
        }
    }

    fn take_cover(&mut self, reply: &str, ctx: &egui::Context) {
        match paper_ai::cover_from_reply(reply) {
            Some(cover) => {
                self.contents.magazine = cover.magazine;
                self.contents.number = cover.number.map(|n| n.to_string()).unwrap_or_default();
                self.contents.year = cover.year.map(|n| n.to_string()).unwrap_or_default();
                self.search_issue(ctx);
            }
            None => self.notice = tr("The assistant couldn't read the cover.").to_string(),
        }
    }

    fn poll_issue(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.contents.recognise.as_ref().and_then(|j| j.result()) {
            self.contents.recognise = None;
            match result {
                Ok(Some(issue)) => {
                    self.saved.issue = Some(IssueRef { source: issue.source.to_string(), id: issue.id, name: issue_name(&issue) });
                    self.changed();
                    self.set_issue(issue, ctx);
                }
                Ok(None) => {
                    self.contents.message = tr("This PDF isn't a magazine Limoniter knows yet. Say which issue it is below, and it will remember.").to_string();
                    self.guess_from_name();
                }
                Err(why) => self.contents.message = why,
            }
        }
        if let Some(result) = self.contents.find.as_ref().and_then(|j| j.result()) {
            self.contents.find = None;
            match result {
                Ok(issues) => {
                    if issues.is_empty() {
                        self.contents.message = tr("No issue like that was found.").to_string();
                    }
                    self.contents.candidates = issues;
                }
                Err(why) => self.contents.message = why,
            }
        }
        if let Some(result) = self.contents.issue_job.as_ref().and_then(|j| j.result()) {
            self.contents.issue_job = None;
            match result {
                Ok(Some(issue)) => self.set_issue(issue, ctx),
                Ok(None) => self.contents.message = tr("The issue this PDF was remembered as isn't in ZXDB now.").to_string(),
                Err(why) => self.contents.message = why,
            }
        }
        if let Some(result) = self.contents.type_ins_job.as_ref().and_then(|j| j.result()) {
            self.contents.type_ins_job = None;
            match result {
                Ok(found) => self.contents.type_ins = found,
                Err(why) => self.contents.message = why,
            }
        }
        if let Some(result) = self.contents.fetch.as_ref().and_then(|(_, j)| j.result()) {
            let label = self.contents.fetch.take().map(|f| f.0).unwrap_or_default();
            match result {
                Ok(path) => {
                    self.contents.message = tf!("{label} is fetched.");
                    self.pending_open = Some(path);
                }
                Err(why) => self.contents.message = why,
            }
        }
        if self.contents.recognise.is_some() || self.contents.find.is_some() || self.contents.issue_job.is_some() || self.contents.type_ins_job.is_some() || self.contents.fetch.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// The file name's own guess at the magazine, to start the search from ("sp17.pdf" tells nothing; "Crash 12.pdf"
    /// does).
    fn guess_from_name(&mut self) {
        let stem = Path::new(&self.name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let letters: String = stem.chars().take_while(|c| !c.is_ascii_digit()).map(|c| if c == '_' || c == '-' { ' ' } else { c }).collect();
        let number: String = stem.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
        if self.contents.magazine.is_empty() {
            self.contents.magazine = letters.trim().to_string();
        }
        if self.contents.number.is_empty() {
            self.contents.number = number;
        }
    }

    // ----- LOAD -----

    /// Fetches a type-in's tape: nothing is read at all. Says why not when ZXDB has none to give.
    pub fn load_type_in(&mut self, entry: usize) {
        let Some(source) = self.source() else {
            return;
        };
        let Some(t) = self.contents.type_ins.get(entry) else {
            return;
        };
        let download = best_tape(&t.entry.downloads).cloned();
        let title = t.entry.title.clone();
        let refused = t.entry.downloads.iter().find(|d| d.kind.is_program() && !d.fetchable).map(|d| d.refused.clone().unwrap_or_default());
        // The page the program is printed on is brought to the front, to be shown beside the tape.
        let page = (t.page as i32 + self.saved.folio - 1).max(0) as usize;
        self.goto(page);
        match download {
            Some(download) => {
                self.contents.message = tf!("Fetching {title}…");
                self.contents.fetch = Some((title, Job::start("paper-fetch", move |progress| source.fetch_file(&download, progress))));
            }
            None => {
                self.contents.message = match refused {
                    Some(why) => tf!("{title} can't be fetched: {why}"),
                    None => tf!("ZXDB has no typed-in tape of {title}. Its listing can be read from the page instead."),
                };
            }
        }
    }

    /// Draws a listing block's box from the prescan (or the index), ready to read.
    pub fn box_from_block(&mut self, page: usize, block: usize, title: &str) -> Option<usize> {
        let blocks = self.saved.prescan.get(page)?.as_ref()?;
        let rect = blocks.get(block)?.rect;
        let index = self.add_box(page, rect);
        self.saved.boxes[index].title = title.to_string();
        Some(index)
    }

    pub fn goto(&mut self, page: usize) {
        if page < self.pages {
            self.page = page;
            self.want(page);
        }
    }
}

/// The tape to fetch for a type-in: one ZXDB says was typed in, else any tape that may be fetched.
pub fn best_tape(downloads: &[catalogue::Download]) -> Option<&catalogue::Download> {
    let tapes: Vec<&catalogue::Download> = downloads.iter().filter(|d| d.kind == catalogue::FileKind::Tape && d.fetchable).collect();
    tapes.iter().find(|d| format!("{} {}", d.kind_text, d.comments.clone().unwrap_or_default()).to_lowercase().contains("typed")).or_else(|| tapes.first()).copied()
}

pub fn issue_name(issue: &Issue) -> String {
    let number = issue.name();
    let date = issue.date();
    match (number.is_empty(), date.is_empty()) {
        (false, false) => format!("{} {number}, {date}", issue.magazine),
        (false, true) => format!("{} {number}", issue.magazine),
        (true, false) => format!("{}, {date}", issue.magazine),
        _ => issue.magazine.clone(),
    }
}

/// The machine a magazine's name suggests (Sinclair, Your Spectrum, Crash: the Spectrum; Commodore, Zzap!: the C64).
pub fn guess_machine(text: &str) -> Option<Machine> {
    let lower = text.to_lowercase();
    if ["sinclair", "spectrum", "crash", "zx"].iter().any(|w| lower.contains(w)) {
        Some(Machine::Spectrum)
    } else if ["commodore", "zzap", "c64", "compute"].iter().any(|w| lower.contains(w)) {
        Some(Machine::C64)
    } else {
        None
    }
}

/// How wide a thumbnail is drawn, in pixels.
pub const THUMB_WIDTH: f32 = 130.0;

#[cfg(test)]
#[path = "paper_tab_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "paper_eval_tests.rs"]
mod eval_tests;

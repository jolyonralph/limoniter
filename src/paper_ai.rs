//! Reading a listing, or an issue's pages, through the person's own Claude Code or Codex: for listings set in a
//! typewriter or typeset font (which our own reader can't match), as a second opinion beside our reading, and to say
//! what an issue holds where ZXDB can't. Limoniter has no account of its own: it runs the tool the person has
//! signed in to, as the code assistant does (`claude -p` with reading tools only, `codex exec` read-only), so it uses
//! their subscription, and the Paper tab says so before the first run. Tests never run the tool: they check the
//! pictures made, the prompts and the way replies are read.
// The Paper tab, which uses these, is in `paper_host`.
#![cfg_attr(not(test), allow(dead_code))]

use crate::basic::ZxDialect;
use crate::catalogue::Job;
use crate::i18n::{tf, tr};
use crate::paper_check::{Doubt, compare};
use crate::paper_read::{Grey, Machine, evened_picture};
use std::path::{Path, PathBuf};

/// The sign the tool is asked to put where a character can't be read.
pub const UNREADABLE: char = '\u{236F}';

/// Which tool reads, as the person chose in the code assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
        }
    }
}

// ---------- Pictures ----------

/// A box's picture for the tool: the paper evened out, scaled up to a good size to read (two or three times, but
/// not past `MOST_SIDE` pixels), as PNG bytes.
pub fn box_picture(crop: &Grey) -> Result<Vec<u8>, String> {
    if crop.width == 0 || crop.height == 0 {
        return Err(tr("The box is empty.").to_string());
    }
    let even = evened_picture(crop);
    let longest = even.width.max(even.height) as f32;
    let factor = if longest * 3.0 <= MOST_SIDE { 3.0 } else if longest * 2.0 <= MOST_SIDE { 2.0 } else { (MOST_SIDE / longest).max(1.0) };
    grey_png(&scale(&even, factor))
}

/// The longest side of a picture sent, in pixels.
pub const MOST_SIDE: f32 = 2400.0;

/// A page for the index: scaled down to about a thousand pixels tall.
pub fn page_picture(page: &Grey) -> Result<Vec<u8>, String> {
    let factor = (INDEX_HEIGHT / page.height.max(1) as f32).min(1.0);
    grey_png(&scale(page, factor))
}

pub const INDEX_HEIGHT: f32 = 1000.0;

/// A picture scaled by a factor, with bilinear sampling (box averaging when it's made smaller).
pub fn scale(image: &Grey, factor: f32) -> Grey {
    if (factor - 1.0).abs() < 1e-3 || image.width == 0 || image.height == 0 {
        return image.clone();
    }
    let (width, height) = (((image.width as f32 * factor).round() as u32).max(1), ((image.height as f32 * factor).round() as u32).max(1));
    let mut pixels = Vec::with_capacity((width * height) as usize);
    let get = |x: i64, y: i64| -> f32 { f32::from(image.pixels[(y.clamp(0, i64::from(image.height) - 1) as usize) * image.width as usize + x.clamp(0, i64::from(image.width) - 1) as usize]) };
    for y in 0..height {
        for x in 0..width {
            let (cx, cy) = ((x as f32 + 0.5) / factor, (y as f32 + 0.5) / factor);
            let value = if factor < 1.0 {
                // The source pixels this one covers, averaged.
                let (x0, x1) = ((cx - 0.5 / factor).floor() as i64, (cx + 0.5 / factor).ceil() as i64);
                let (y0, y1) = ((cy - 0.5 / factor).floor() as i64, (cy + 0.5 / factor).ceil() as i64);
                let (mut sum, mut count) = (0.0, 0.0);
                for sy in y0..y1.max(y0 + 1) {
                    for sx in x0..x1.max(x0 + 1) {
                        sum += get(sx, sy);
                        count += 1.0;
                    }
                }
                sum / count
            } else {
                let (fx, fy) = (cx - 0.5, cy - 0.5);
                let (x0, y0) = (fx.floor(), fy.floor());
                let (ax, ay) = (fx - x0, fy - y0);
                let (x0, y0) = (x0 as i64, y0 as i64);
                let top = get(x0, y0) * (1.0 - ax) + get(x0 + 1, y0) * ax;
                let bottom = get(x0, y0 + 1) * (1.0 - ax) + get(x0 + 1, y0 + 1) * ax;
                top * (1.0 - ay) + bottom * ay
            };
            pixels.push(value.round().clamp(0.0, 255.0) as u8);
        }
    }
    Grey { width, height, pixels }
}

/// A grey picture as PNG bytes.
pub fn grey_png(image: &Grey) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&image.pixels).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

// ---------- Prompts ----------

/// The words that ask for a box to be copied: the machine, its keywords, and the rules of copying.
pub fn listing_prompt(machine: Machine, picture: &Path, columns: usize) -> String {
    let keywords = keyword_list(machine);
    let name = machine.name();
    let rule = match machine {
        Machine::Spectrum => "A line number is printed right-aligned in four columns, then a space, then the line.",
        Machine::C64 => "A line number is printed at the left, then a space, then the line.",
    };
    format!(
        "The picture {picture} is part of a program listing printed in a magazine for the {name}, in BASIC, {columns} characters to a row. \
Read the picture and copy the listing exactly as printed.\n\n\
Rules:\n\
- One printed row of the picture is one line of your answer. A program line too long for the row carries on in the next printed row, which has no line number: keep it as a separate row, as printed, and do not join them.\n\
- {rule}\n\
- Keep every space, including the spaces at the start of a row.\n\
- Copy what is printed, never what you think the program should be. Do not correct spelling, add missing characters or fix errors in the program.\n\
- Where a character cannot be read, put {UNREADABLE} in its place. Do not guess.\n\
- BASIC's keywords are printed as words: {keywords}.\n\
- Do not leave anything out, add anything, or explain.\n\n\
Reply with the rows only, in one fenced code block.",
        picture = picture.display()
    )
}

/// The BASIC keywords of a machine, as one line for a prompt.
fn keyword_list(machine: Machine) -> String {
    let words = match machine {
        Machine::Spectrum => crate::basic::keywords(Some(ZxDialect::Spectrum)),
        Machine::C64 => crate::basic::keywords(None),
    };
    words.join(" ")
}

/// The rows in a reply: the first fenced block's lines, or the whole reply if it has no fence. Spaces are kept and
/// lines with nothing but spaces at the end of the block are dropped.
pub fn rows_from_reply(reply: &str) -> Vec<String> {
    let text = reply.replace("\r\n", "\n").replace('\r', "\n");
    let mut rows: Vec<String> = Vec::new();
    let mut inside = false;
    let mut fenced = false;
    for line in text.split('\n') {
        if line.trim_start().starts_with("```") {
            if inside {
                break;
            }
            inside = true;
            fenced = true;
            continue;
        }
        if inside {
            rows.push(line.trim_end().to_string());
        }
    }
    if !fenced {
        rows = text.split('\n').map(|l| l.trim_end().to_string()).collect();
    }
    while rows.last().is_some_and(|r| r.is_empty()) {
        rows.pop();
    }
    while rows.first().is_some_and(|r| r.is_empty()) {
        rows.remove(0);
    }
    rows
}

/// What's doubtful about the tool's reading: every character it marked as unreadable.
pub fn unreadable_doubts(rows: &[String], part: usize) -> Vec<Doubt> {
    let mut doubts = Vec::new();
    for (row, text) in rows.iter().enumerate() {
        for (column, ch) in text.chars().enumerate() {
            if ch == UNREADABLE {
                doubts.push(Doubt { part, row, column, why: tr("The assistant couldn't read this character.").to_string() });
            }
        }
    }
    doubts
}

/// Where two readings of a box differ (ours first), and what the assistant couldn't read.
pub fn doubts_between(ours: &[String], theirs: &[String], part: usize) -> Vec<Doubt> {
    let mut doubts = compare(ours, theirs, part);
    doubts.extend(unreadable_doubts(theirs, part));
    doubts.sort_by_key(|d| (d.row, d.column));
    doubts
}

// ---------- Running the tool ----------

/// The command line with the picture attached, for a tool that takes pictures by an option (Codex's `-i`, put right
/// after `exec` so it doesn't swallow the `-` that follows). Claude Code reads the file the prompt names instead.
pub fn command_with_picture(tool: Tool, line: &str, picture: &Path) -> String {
    match tool {
        Tool::Claude => line.to_string(),
        Tool::Codex => match line.find(" exec ") {
            Some(at) => {
                let (head, tail) = line.split_at(at + " exec".len());
                format!("{head} -i \"{}\"{tail}", picture.display())
            }
            None => line.to_string(),
        },
    }
}

/// Runs the tool on a prompt with its pictures in a folder of its own, on a thread of its own; the reply comes when
/// it's ready. `wake` asks the window to look again.
pub fn run(tool: Tool, line: String, folder: PathBuf, picture: Option<PathBuf>, prompt: String, wake: impl Fn() + Send + 'static) -> Job<String> {
    Job::start("paper-ai", move |progress| {
        let answer = run_blocking(tool, &line, &folder, picture.as_deref(), prompt, progress);
        wake();
        answer
    })
}

/// Runs the tool and waits for its reply (stopped, if `progress` is told to stop).
pub fn run_blocking(tool: Tool, line: &str, folder: &Path, picture: Option<&Path>, prompt: String, progress: &crate::catalogue::Progress) -> Result<String, String> {
    let line = match picture {
        Some(picture) => command_with_picture(tool, line, picture),
        None => line.to_string(),
    };
    let mut command = crate::platform::shell_command(&line);
    command.current_dir(folder);
    let mut child = command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| tf!("Couldn't start it.\n\n{e}"))?;
    let process = child.id();
    let mut stdin = child.stdin.take();
    std::thread::spawn(move || {
        if let Some(stdin) = &mut stdin {
            // A tool that doesn't read its input closes it, which is no matter.
            let _ = std::io::Write::write_all(stdin, prompt.as_bytes());
        }
    });
    let mut errors_pipe = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(pipe) = &mut errors_pipe {
            let _ = pipe.take(MOST_REPLY as u64).read_to_end(&mut text);
        }
        String::from_utf8_lossy(&text).into_owned()
    });
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut reply = Vec::new();
        if let Some(out) = &mut out {
            let _ = out.take(MOST_REPLY as u64).read_to_end(&mut reply);
        }
        reply
    });
    // Stopping kills the whole tool, which then ends the reading threads.
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if progress.stopping() => {
                crate::platform::kill_tree(process);
                let _ = child.wait();
                return Err(tr("Stopped.").to_string());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(e) => break Err(e),
        }
    };
    let reply = String::from_utf8_lossy(&reader.join().unwrap_or_default()).into_owned();
    let errors = errors.join().unwrap_or_default();
    match status {
        Ok(status) if status.success() && !reply.trim().is_empty() => Ok(reply),
        Ok(status) => {
            let said = if errors.trim().is_empty() { reply.trim().to_string() } else { errors.trim().to_string() };
            let tail: String = said.chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect();
            Err(tf!("It stopped without an answer{}.{}", status.code().map_or_else(String::new, |code| tf!(", with exit code {code}")), if tail.is_empty() { String::new() } else { format!("\n\nIt said:\n{tail}") }))
        }
        Err(e) => Err(tf!("Couldn't wait for it: {e}")),
    }
}

use std::io::Read as _;

const MOST_REPLY: usize = 8 * 1024 * 1024;

/// What a run is likely to cost, in words, to show before the first one: the person's own subscription pays.
pub fn estimate(pictures: usize, rows: usize) -> String {
    // A picture of 1,000 by 700 pixels is about 1,000 tokens; the prompt and the rows copied add the rest.
    let tokens = pictures * 1_300 + rows * 45;
    tf!("About {pictures} picture(s), roughly {tokens} tokens: a few cents of your own usage.")
}

/// The note shown before the first run, whoever's tool it is.
pub fn subscription_note(tool: Tool) -> String {
    tf!("This sends the pictures of the boxes to {} through the {} command on this computer, signed in to your own account, so it counts against your own subscription. Nothing is sent anywhere else.", match tool {
        Tool::Claude => "Anthropic",
        Tool::Codex => "OpenAI",
    }, tool.name())
}

// ---------- The issue's index ----------

/// One listing block the assistant named on a page.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IndexEntry {
    pub page: usize,
    /// Which block on the page, counted from 1 in reading order (left to right, top to bottom) among those the
    /// prescan found.
    pub block: usize,
    pub title: String,
    pub machine: String,
    /// The page and block this one carries on from.
    pub continues: Option<(usize, usize)>,
}

/// The words asking for a few pages' listings to be named. `blocks` is how many blocks the prescan found on each
/// page (`pages` are the page numbers as the person counts them, from 1).
pub fn index_prompt(pictures: &[(usize, PathBuf, usize)]) -> String {
    let mut files = String::new();
    for (page, path, blocks) in pictures {
        files.push_str(&format!("- page {page}: {}, with {blocks} block(s) that look like listings\n", path.display()));
    }
    format!(
        "These pictures are pages of a 1980s home computer magazine. Each page has some blocks that look like printed program listings (rows of fixed-width characters), numbered from 1 in reading order: top to bottom, and left to right among blocks side by side.\n\n{files}\n\
For each such block, give the title of the program it belongs to (from the headline or the listing's own first lines), the computer it is for, and, if it carries on from a block on another page, which one. \
Reply with one fenced code block holding a JSON array, nothing else, each item like \
{{\"page\": 57, \"block\": 1, \"title\": \"Arena of Vulcan\", \"machine\": \"ZX Spectrum\", \"continues\": {{\"page\": 56, \"block\": 3}}}} \
with \"continues\" null when it starts a program. Leave out a block that is not a program listing."
    )
}

/// The entries in an index reply.
pub fn index_from_reply(reply: &str) -> Vec<IndexEntry> {
    let Some(from) = reply.find('[') else {
        return Vec::new();
    };
    let Some(to) = reply.rfind(']') else {
        return Vec::new();
    };
    let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(&reply[from..=to]) else {
        return Vec::new();
    };
    values
        .iter()
        .filter_map(|v| {
            let number = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).map(|n| n as usize);
            let continues = v.get("continues").filter(|c| c.is_object()).and_then(|c| Some((number(c.get("page")?)?, number(c.get("block")?)?)));
            Some(IndexEntry {
                page: number(v.get("page")?)?,
                block: number(v.get("block")?).unwrap_or(1),
                title: v.get("title").and_then(|t| t.as_str()).unwrap_or("").trim().to_string(),
                machine: v.get("machine").and_then(|t| t.as_str()).unwrap_or("").trim().to_string(),
                continues,
            })
        })
        .collect()
}

// ---------- The cover ----------

/// What the cover said: the magazine's name, and its issue's number, year and month, as far as it could be read.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CoverReading {
    pub magazine: String,
    pub number: Option<i32>,
    pub year: Option<i32>,
    pub month: Option<u32>,
}

pub fn cover_prompt(picture: &Path) -> String {
    format!(
        "The picture {} is the cover of a magazine. Tell me the magazine's name, the issue's number, and the month and year on it. \
Reply with one fenced code block holding a JSON object, nothing else: {{\"magazine\": \"...\", \"number\": 17, \"year\": 1984, \"month\": 3}}, with null for anything the cover doesn't say.",
        picture.display()
    )
}

pub fn cover_from_reply(reply: &str) -> Option<CoverReading> {
    let (from, to) = (reply.find('{')?, reply.rfind('}')?);
    let value: serde_json::Value = serde_json::from_str(reply.get(from..=to)?).ok()?;
    let int = |name: &str| value.get(name).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())));
    let magazine = value.get("magazine")?.as_str()?.trim().to_string();
    (!magazine.is_empty()).then(|| CoverReading { magazine, number: int("number").map(|n| n as i32), year: int("year").map(|n| n as i32), month: int("month").filter(|m| (1..=12).contains(m)).map(|m| m as u32) })
}

/// Where the pictures for the tool are kept while it works: a folder of its own under the system's temporary one,
/// made for each run and removed after.
pub fn work_folder() -> Result<PathBuf, String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let folder = std::env::temp_dir().join(format!("limoniter-paper-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&folder).map_err(|e| tf!("Couldn't make a folder for the pictures: {e}"))?;
    Ok(folder)
}

#[cfg(test)]
#[path = "paper_ai_tests.rs"]
mod tests;

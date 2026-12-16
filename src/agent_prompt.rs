//! What goes into a prompt for an AI agent besides the words: pictures, and what the editor shows (the open file, the
//! selection, that file's problems), and how each tool takes them. Also the list of slash commands and skills offered
//! when `/` is typed. Nothing here draws or starts a tool.

use std::path::{Path, PathBuf};

// ---------- Pictures ----------

/// A picture ready to send: in a form the tools take (PNG, JPEG, GIF or WebP) and within their limits.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub mime: &'static str,
    pub data: Vec<u8>,
    /// What it's called in the row of thumbnails.
    pub name: String,
}

/// The longest side the tools take: Claude Code shrinks anything larger than this before it goes to the model.
pub const MOST_SIDE: usize = 2000;
/// The most bytes of a picture: Claude Code's API takes 5 MiB of base64, which is three quarters of that in bytes.
pub const MOST_BYTES: usize = 5 * 1024 * 1024 * 3 / 4;
/// The most pictures in one prompt.
pub const MOST_IMAGES: usize = 8;

impl Image {
    /// The picture as a `data:` address, which is how Codex takes one.
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, crate::conversions::base64_encode(&self.data, false))
    }

    fn base64(&self) -> String {
        crate::conversions::base64_encode(&self.data, false)
    }
}

/// Which of the four kinds the tools take these bytes are, and its size in pixels if the header says.
fn sniff(bytes: &[u8]) -> Option<(&'static str, Option<(usize, usize)>)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1A\n") {
        let size = (bytes.len() >= 24).then(|| (u32::from_be_bytes(bytes[16..20].try_into().unwrap()) as usize, u32::from_be_bytes(bytes[20..24].try_into().unwrap()) as usize));
        return Some(("image/png", size));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let size = (bytes.len() >= 10).then(|| (u16::from_le_bytes([bytes[6], bytes[7]]) as usize, u16::from_le_bytes([bytes[8], bytes[9]]) as usize));
        return Some(("image/gif", size));
    }
    if crate::quantise::is_webp(bytes) {
        let size = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok().map(|d| d.dimensions()).map(|(w, h)| (w as usize, h as usize));
        return Some(("image/webp", size));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("image/jpeg", jpeg_size(bytes)));
    }
    None
}

/// A JPEG's size, from the first "start of frame" marker.
fn jpeg_size(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xFF {
            at += 1;
            continue;
        }
        let marker = bytes[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return Some((u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]) as usize, u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]) as usize));
        }
        if marker == 0xD8 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            at += 2;
        } else {
            at += 2 + u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]) as usize;
        }
    }
    None
}

/// Makes a picture fit inside `side` pixels each way, keeping its shape (a box filter, which is plenty for
/// something the model will look at).
pub(crate) fn shrink(width: usize, height: usize, rgba: &[u8], side: usize) -> (usize, usize, Vec<u8>) {
    if width <= side && height <= side {
        return (width, height, rgba.to_vec());
    }
    let scale = side as f64 / width.max(height) as f64;
    let (new_width, new_height) = (((width as f64 * scale).round() as usize).max(1), ((height as f64 * scale).round() as usize).max(1));
    let mut out = Vec::with_capacity(new_width * new_height * 4);
    for y in 0..new_height {
        let (top, bottom) = (y * height / new_height, ((y + 1) * height).div_ceil(new_height).min(height));
        for x in 0..new_width {
            let (left, right) = (x * width / new_width, ((x + 1) * width).div_ceil(new_width).min(width));
            let mut sum = [0u32; 4];
            let mut count = 0;
            for row in top..bottom.max(top + 1) {
                for column in left..right.max(left + 1) {
                    let at = (row * width + column) * 4;
                    for (s, v) in sum.iter_mut().zip(&rgba[at..at + 4]) {
                        *s += u32::from(*v);
                    }
                    count += 1;
                }
            }
            out.extend(sum.iter().map(|s| (s / count) as u8));
        }
    }
    (new_width, new_height, out)
}

pub(crate) fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Balanced);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// A JPEG of the picture, for one a PNG of would be too big (a photograph). Transparent parts go onto white.
fn encode_jpeg(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u32::from(p[3]);
            [0, 1, 2].map(|i| ((u32::from(p[i]) * a + 255 * (255 - a)) / 255) as u8)
        })
        .collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 85).encode(&rgb, width as u16, height as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

/// A picture from raw pixels (the clipboard's), as an `Image`.
pub fn from_pixels(name: &str, width: usize, height: usize, rgba: &[u8]) -> Result<Image, String> {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return Err(crate::i18n::tr("That isn't a picture.").to_string());
    }
    fit(name, width, height, &rgba[..width * height * 4])
}

/// Makes pixels into a PNG (a JPEG if that's too big for the tools), scaled down until it's within their limits.
fn fit(name: &str, width: usize, height: usize, rgba: &[u8]) -> Result<Image, String> {
    let mut side = MOST_SIDE;
    loop {
        let (w, h, pixels) = shrink(width, height, rgba, side);
        let png = encode_png(w, h, &pixels)?;
        if png.len() <= MOST_BYTES {
            return Ok(Image { mime: "image/png", data: png, name: name.to_string() });
        }
        let jpeg = encode_jpeg(w, h, &pixels)?;
        if jpeg.len() <= MOST_BYTES {
            return Ok(Image { mime: "image/jpeg", data: jpeg, name: name.to_string() });
        }
        if side <= 64 {
            return Err(crate::i18n::tr("The picture is too big to send, even scaled down.").to_string());
        }
        side = side * 3 / 4;
    }
}

/// A picture file's bytes made ready: sent as they are if they are one of the four kinds the tools take and are
/// within their limits; otherwise (another kind of picture Limoniter reads, or one too large) read, scaled down if it
/// needs it, and made into a PNG.
pub fn prepare(name: &str, bytes: &[u8]) -> Result<Image, String> {
    let short = Path::new(name).file_name().map_or_else(|| name.to_string(), |n| n.to_string_lossy().into_owned());
    if let Some((mime, size)) = sniff(bytes) {
        let small = size.is_some_and(|(w, h)| w <= MOST_SIDE && h <= MOST_SIDE);
        if small && bytes.len() <= MOST_BYTES {
            return Ok(Image { mime, data: bytes.to_vec(), name: short });
        }
        // A GIF can't be read here, so one that's too big can't be made smaller.
        if mime == "image/gif" {
            return Err(crate::i18n::tf!("{name} is too big for a GIF to be sent.", name = short));
        }
    }
    let picture = crate::quantise::read_picture(name, bytes)?;
    fit(&short, picture.width, picture.height, &picture.rgba)
}

/// Whether a file name looks like a picture the panel should take when it's dropped on it (a picture of an older
/// machine is for opening, not for telling an agent about).
pub fn is_picture_name(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
}

// ---------- What the editor shows ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

impl Severity {
    fn word(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Information => "info",
            Severity::Hint => "hint",
        }
    }
}

/// A problem a language server found, with its line counted from 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub line: usize,
    pub severity: Severity,
    pub message: String,
}

impl Problem {
    /// From a language server's own form of a problem (`severity`, `message`, `range`), as the editor keeps it.
    pub fn from_json(value: &serde_json::Value) -> Self {
        let severity = match value.get("severity").and_then(serde_json::Value::as_u64) {
            Some(2) => Severity::Warning,
            Some(3) => Severity::Information,
            Some(4) => Severity::Hint,
            _ => Severity::Error,
        };
        let line = value.get("range").and_then(|r| r.get("start")).and_then(|s| s.get("line")).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize + 1;
        Problem { line, severity, message: value.get("message").and_then(serde_json::Value::as_str).unwrap_or("").to_string() }
    }
}

/// The lines selected, counted from 1, and their text.
#[derive(Clone, Debug, PartialEq)]
pub struct Selected {
    pub first: usize,
    pub last: usize,
    pub text: String,
}

/// What the editor shows, as the three parts the person can leave out one by one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorContext {
    pub file: Option<PathBuf>,
    pub selection: Option<Selected>,
    pub problems: Vec<Problem>,
}

/// The parts the person has left out of the next prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub file: bool,
    pub selection: bool,
    pub problems: bool,
}

/// The most of a selection that goes with a prompt, and of problems.
pub const MOST_SELECTED: usize = 20_000;
pub const MOST_PROBLEMS: usize = 20;

impl EditorContext {
    pub fn is_empty(&self) -> bool {
        self.file.is_none() && self.selection.is_none() && self.problems.is_empty()
    }

    /// What's left once the parts left out are taken away, or None if nothing is. The selection and the problems
    /// are of the file, so they go when it does.
    pub fn without(&self, left_out: LeftOut) -> Option<EditorContext> {
        let file = if left_out.file { None } else { self.file.clone() };
        let selection = if left_out.selection || left_out.file { None } else { self.selection.clone() };
        let problems = if left_out.problems || left_out.file { Vec::new() } else { self.problems.clone() };
        let kept = EditorContext { file, selection, problems };
        (!kept.is_empty()).then_some(kept)
    }

    /// The words for each part, for the row above the box and the transcript: the file's name, the lines selected, the
    /// number of problems. A part that isn't there has none.
    pub fn labels(&self, folder: &Path) -> (Option<String>, Option<String>, Option<String>) {
        let file = self.file.as_ref().map(|file| Path::new(&crate::agent_claude::short_path(file, folder)).file_name().map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned()));
        let selection = self.selection.as_ref().map(|selected| if selected.first == selected.last { crate::i18n::tf!("line {}", selected.first) } else { crate::i18n::tf!("lines {}\u{2013}{}", selected.first, selected.last) });
        let problems = (!self.problems.is_empty()).then(|| if self.problems.len() == 1 { crate::i18n::tr("1 problem").to_string() } else { crate::i18n::tf!("{} problems", self.problems.len()) });
        (file, selection, problems)
    }

    /// The row's words: "main.rs · lines 3–9 · 2 problems".
    pub fn summary(&self, folder: &Path) -> String {
        let (file, selection, problems) = self.labels(folder);
        [file, selection, problems].into_iter().flatten().collect::<Vec<_>>().join(" \u{B7} ")
    }

    fn cut_selection(&self) -> Option<(&Selected, String)> {
        let selected = self.selection.as_ref()?;
        Some((selected, selected.text.chars().take(MOST_SELECTED).collect()))
    }

    fn problem_lines(&self) -> Vec<String> {
        self.problems.iter().take(MOST_PROBLEMS).map(|p| format!("line {}: {}: {}", p.line, p.severity.word(), p.message.lines().next().unwrap_or(""))).collect()
    }

    /// The pieces as Claude Code's own editor integrations put them in a prompt: an `ide_opened_file` and an
    /// `ide_selection` tag with the words the program recognises (it hides them again in its own transcript), and the
    /// problems in plain words (its integrations offer them as a tool instead; Limoniter's server does too).
    pub fn claude_blocks(&self, folder: &Path) -> Vec<String> {
        let shown = |path: &Path| crate::agent_claude::short_path(path, folder);
        let mut blocks = Vec::new();
        let Some(file) = &self.file else { return blocks };
        match self.cut_selection() {
            Some((selected, text)) => {
                let lines = if selected.first == selected.last { String::new() } else { format!("the lines {} to {} ", selected.first, selected.last) };
                let lines = if lines.is_empty() { format!("the line {} ", selected.first) } else { lines };
                blocks.push(format!("<ide_selection>The user selected {lines}from {}:\n{text}\n\nThis may or may not be related to the current task.</ide_selection>", shown(file)));
            }
            None => blocks.push(format!("<ide_opened_file>The user opened the file {} in the IDE. This may or may not be related to the current task.</ide_opened_file>", shown(file))),
        }
        let problems = self.problem_lines();
        if !problems.is_empty() {
            blocks.push(format!("The editor shows these problems in {}:\n{}", shown(file), problems.join("\n")));
        }
        blocks
    }

    /// The same as plain text, in the form Codex's own editor extension sends: one block of headed parts.
    pub fn plain_text(&self, folder: &Path) -> String {
        let shown = |path: &Path| crate::agent_claude::short_path(path, folder);
        let Some(file) = &self.file else { return String::new() };
        let mut text = format!("# Context from my IDE setup:\n\n## Active file: {}\n", shown(file));
        if let Some((selected, cut)) = self.cut_selection() {
            text.push_str(&format!("\n## Active selection of the file (lines {} to {}):\n{cut}\n", selected.first, selected.last));
        }
        let problems = self.problem_lines();
        if !problems.is_empty() {
            text.push_str(&format!("\n## Problems the editor shows in the file:\n{}\n", problems.join("\n")));
        }
        text
    }
}

// ---------- The prompt ----------

/// What the person sends the agent: the words, pictures, and what the editor shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prompt {
    pub text: String,
    pub images: Vec<Image>,
    pub context: Option<EditorContext>,
}

impl Prompt {
    pub fn text(text: impl Into<String>) -> Self {
        Prompt { text: text.into(), ..Prompt::default() }
    }

    /// Whether there's something to send.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.images.is_empty()
    }

    /// The words under the person's message in the transcript, saying what went with it; empty if nothing did.
    pub fn sent_with(&self, folder: &Path) -> String {
        let mut parts = Vec::new();
        if let Some(context) = &self.context {
            parts.push(context.summary(folder));
        }
        if !self.images.is_empty() {
            parts.push(if self.images.len() == 1 { crate::i18n::tr("1 picture").to_string() } else { crate::i18n::tf!("{} pictures", self.images.len()) });
        }
        parts.join(" \u{B7} ")
    }

    /// The message's content as Claude Code takes it on `--input-format stream-json`: the bare text when that is all
    /// there is, otherwise content blocks (the editor's context, then the pictures, then the words).
    pub fn claude_content(&self, folder: &Path) -> serde_json::Value {
        use serde_json::json;
        if self.images.is_empty() && self.context.is_none() {
            return json!(self.text);
        }
        let mut blocks: Vec<serde_json::Value> = Vec::new();
        if let Some(context) = &self.context {
            blocks.extend(context.claude_blocks(folder).into_iter().map(|text| json!({"type": "text", "text": text})));
        }
        for image in &self.images {
            blocks.push(json!({"type": "image", "source": {"type": "base64", "media_type": image.mime, "data": image.base64()}}));
        }
        // A picture with no words still needs a text block for the tool to take it as a message.
        blocks.push(json!({"type": "text", "text": if self.text.trim().is_empty() { "What do you make of this?" } else { self.text.as_str() }}));
        json!(blocks)
    }

    /// The items of Codex's `turn/start` input for the pictures, then the words (what the editor shows goes as
    /// `additionalContext`, or as text in front when Codex doesn't take that).
    pub fn codex_input(&self, context_text: Option<&str>) -> Vec<serde_json::Value> {
        use serde_json::json;
        let mut input = Vec::new();
        if let Some(text) = context_text.filter(|t| !t.is_empty()) {
            input.push(json!({"type": "text", "text": text}));
        }
        for image in &self.images {
            input.push(json!({"type": "image", "url": image.data_url()}));
        }
        input.push(json!({"type": "text", "text": if self.text.trim().is_empty() { "What do you make of this?" } else { self.text.as_str() }}));
        input
    }
}

impl From<&str> for Prompt {
    fn from(text: &str) -> Self {
        Prompt::text(text)
    }
}

impl From<String> for Prompt {
    fn from(text: String) -> Self {
        Prompt::text(text)
    }
}

/// A prompt is the text it was typed as, for the places that only care about the words.
impl PartialEq<String> for Prompt {
    fn eq(&self, other: &String) -> bool {
        self.images.is_empty() && self.context.is_none() && &self.text == other
    }
}

// ---------- Slash commands and skills ----------

/// A command or skill the session offers when `/` is typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    /// What it takes after its name: `<file>`, `[message]`.
    pub hint: String,
    /// Other names it answers to.
    pub aliases: Vec<String>,
}

/// What's typed at the start of the box as a command's name, if it's the start of one: `/co` gives "co". Once there's
/// a space (the arguments have begun) it's no longer being chosen.
pub fn slash_at_start(draft: &str) -> Option<&str> {
    let rest = draft.strip_prefix('/')?;
    (!rest.contains(char::is_whitespace)).then_some(rest)
}

/// The commands that fit what's been typed: those with it in their name first (the best match first), then those that
/// have it in their description. At most `most` are given.
pub fn filter_commands<'a>(commands: &'a [SlashCommand], typed: &str, most: usize) -> Vec<&'a SlashCommand> {
    let typed = typed.to_lowercase();
    let mut found: Vec<(u8, &SlashCommand)> = commands
        .iter()
        .filter_map(|c| {
            let name = c.name.to_lowercase();
            let rank = if name == typed {
                0
            } else if name.starts_with(&typed) || c.aliases.iter().any(|a| a.to_lowercase().starts_with(&typed)) {
                1
            } else if name.split([':', '-']).any(|part| part.starts_with(&typed)) {
                2
            } else if name.contains(&typed) {
                3
            } else if c.description.to_lowercase().contains(&typed) {
                4
            } else {
                return None;
            };
            Some((rank, c))
        })
        .collect();
    found.sort_by_key(|(rank, c)| (*rank, c.name.len()));
    found.into_iter().take(most).map(|(_, c)| c).collect()
}

/// The box's content once a command is chosen: its name and a space, ready for what it takes.
pub fn complete_command(draft: &mut String, command: &SlashCommand) {
    *draft = format!("/{} ", command.name);
}

// ---------- Settings ----------

/// Kept in its own small group so that an older Limoniter, which rewrites what it knows, loses nothing else.
/// Both off unless asked for. Since 0.22.1 each message names the file in front, and the agent reads it, or any other,
/// itself when it needs to; what's selected and the problems can still go with one message, from the row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PromptPrefs {
    /// Whether what's selected in the file in front, and its problems, go with each prompt unless the person leaves
    /// them out of that one. The file's name always goes (unless left out).
    pub send_context: bool,
    /// agent22: a picture the agent writes or names opens as a tab in the background, once (off unless asked for).
    pub open_pictures: bool,
}


impl PromptPrefs {
    pub fn to_settings(self) -> String {
        format!("agent_send_editor={}\nagent_open_pictures={}\n", self.send_context, self.open_pictures)
    }

    /// Takes one line of the settings file if it's this group's.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        if name == "agent_send_editor" {
            self.send_context = value == "true";
            return true;
        }
        // 0.22.0 wrote its default (on) for everyone, chosen or not, so it's left behind: off now unless asked for.
        if name == "agent_send_context" {
            return true;
        }
        if name == "agent_open_pictures" {
            self.open_pictures = value == "true";
            return true;
        }
        false
    }
}

#[cfg(test)]
#[path = "agent_prompt_tests.rs"]
mod tests;

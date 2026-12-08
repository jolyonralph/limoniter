//! Raw ZX Spectrum UDG and character set files, as the Character and sprite editor keeps them.
//!
//! The file is 8 bytes a character, top row first, the top bit the leftmost pixel, 1 for ink; characters one after
//! another, UDG A first (or CHR$ 32 first for a font); no header, padding or colour. N×8 bytes is N characters. A
//! full 48K UDG set is 21 of them (CHR$ 144 to 164), loaded at 65368 (USR "A") unless a program moves them; a font's
//! 96 characters (768 bytes) are for CHARS (23606/7), which holds the address minus 256. Colour is the program's:
//! INK, PAPER, BRIGHT, and OVER 1 to draw by XOR, as an animation does.
//!
//! This file holds what the editor keeps beside the pictures (where the file is, its load address, what's after the
//! last whole character), the TAP form (one CODE block), reading CODE blocks back from a tape, the animation preview's
//! frames and how they're drawn, and the report File properties gives a `.udg` file.

use crate::pixel_editor::{Editor, Kind, Sheet};
use eframe::egui::{self, Color32, Sense, Ui, vec2};
use std::path::{Path, PathBuf};

/// Where the 48K Spectrum's UDGs load: USR "A".
pub const UDG_ADDRESS: u16 = 65368;
/// A character set of 96 characters (CHR$ 32 to 127), in bytes.
pub const SET_BYTES: usize = 768;
/// The characters in a set.
pub const SET_CHARS: usize = 96;
/// Where a font file goes if it doesn't say: ending just below the UDGs, so the font (or several) and the UDGs all fit
/// at the top of a 48K's memory (a set of 768 bytes at 64600, CHARS 64344). Never the ROM's own font at 15616: a TAP
/// can't load into ROM.
pub fn font_address(file_length: usize) -> u16 {
    UDG_ADDRESS.saturating_sub(u16::try_from(file_length).unwrap_or(u16::MAX)).max(23296)
}

/// What a file's characters are taken as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// UDGs: N×8 bytes, A first.
    Udgs,
    /// Whole character sets of 96, CHR$ 32 first, one after another.
    Sets,
}

/// What the editor keeps for a raw Spectrum file.
#[derive(Clone, Debug, PartialEq)]
pub struct ZxFile {
    /// The file it was read from and is saved back to.
    pub path: Option<PathBuf>,
    pub layout: Layout,
    /// For sets: which one the list shows.
    pub set: usize,
    /// The bytes after the last whole character, kept to be written back as they were.
    pub spare: Vec<u8>,
    /// Where the first character loads.
    pub address: u16,
    /// The name of a TAP file's CODE block.
    pub name: String,
    /// The bytes as they are on the disk, to tell whether there's something to save.
    pub saved: Vec<u8>,
    pub anim: Anim,
}

impl ZxFile {
    /// How many sets the characters make, the last perhaps short.
    pub fn sets(&self, chars: usize) -> usize {
        chars.div_ceil(SET_CHARS).max(1)
    }

    /// The characters the list shows: all of them for UDGs, one set's for sets.
    pub fn shown(&self, chars: usize) -> std::ops::Range<usize> {
        match self.layout {
            Layout::Udgs => 0..chars,
            Layout::Sets => {
                let set = self.set.min(self.sets(chars) - 1);
                set * SET_CHARS..((set + 1) * SET_CHARS).min(chars)
            }
        }
    }

    /// Where the set shown loads.
    pub fn set_address(&self, set: usize) -> u16 {
        self.address.wrapping_add((set * SET_BYTES) as u16)
    }
}

/// The animation preview: which characters make each frame, how fast, and how it's drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    /// One line a row of the frame; a frame's characters are across the lines, `width` of them to each frame.
    /// A letter (A is the first) or a number (0 is the first) names a character; `_` is blank.
    pub text: String,
    pub width: usize,
    /// Frames a second.
    pub rate: f32,
    pub ink: u8,
    pub paper: u8,
    pub bright: bool,
    /// OVER 1: each frame is XORed onto what's on the screen, the one before taken off first.
    pub over: bool,
    pub playing: bool,
    pub frame: usize,
    /// When the frame last changed, in egui's seconds.
    pub changed: f64,
}

impl Default for Anim {
    fn default() -> Self {
        Anim { text: String::new(), width: 1, rate: 4.0, ink: 0, paper: 7, bright: false, over: false, playing: false, frame: 0, changed: 0.0 }
    }
}

impl Anim {
    /// The settings kept beside the file, as lines of `key=value` (the sequence's lines joined with `|`).
    pub fn to_text(&self) -> String {
        format!("sequence={}\nwidth={}\nrate={}\nink={}\npaper={}\nbright={}\nover={}\n", self.text.lines().collect::<Vec<_>>().join("|"), self.width, self.rate, self.ink, self.paper, self.bright, self.over)
    }

    pub fn from_text(text: &str) -> Anim {
        let mut anim = Anim::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key {
                "sequence" => anim.text = value.split('|').collect::<Vec<_>>().join("\n"),
                "width" => anim.width = value.parse().ok().filter(|w| (1..=8).contains(w)).unwrap_or(1),
                "rate" => anim.rate = value.parse().ok().filter(|r: &f32| (0.2..=50.0).contains(r)).unwrap_or(4.0),
                "ink" => anim.ink = value.parse().ok().filter(|c| *c < 8).unwrap_or(0),
                "paper" => anim.paper = value.parse().ok().filter(|c| *c < 8).unwrap_or(7),
                "bright" => anim.bright = value == "true",
                "over" => anim.over = value == "true",
                _ => {}
            }
        }
        anim
    }
}

/// A frame: its characters row by row, `None` where it's blank.
pub type Frame = Vec<Option<usize>>;

/// The frames a sequence names. Each line is one row of the frames, a token for each character across all of them:
/// with `width` 1 and the lines "A B D F" and "_ C E G" the frames are A over blank, B over C, D over E and F over G.
/// `chars` is how many characters there are, which a token must be inside.
pub fn frames(text: &str, width: usize, chars: usize) -> Result<Vec<Frame>, String> {
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|r| !r.is_empty()).collect();
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let width = width.max(1);
    let across = rows[0].len();
    if rows.iter().any(|r| r.len() != across) {
        return Err(crate::i18n::tr("Every line of the sequence needs the same number of characters.").into());
    }
    if !across.is_multiple_of(width) {
        return Err(crate::i18n::tf!("Each line has {across} characters, which {width} to a frame doesn't divide."));
    }
    let mut out = vec![Vec::new(); across / width];
    for row in &rows {
        for (at, token) in row.iter().enumerate() {
            let cell = match *token {
                "_" | "-" | "." => None,
                t => {
                    let index = if let Ok(n) = t.parse::<usize>() {
                        n
                    } else if t.len() == 1 && t.as_bytes()[0].is_ascii_alphabetic() {
                        usize::from(t.as_bytes()[0].to_ascii_uppercase() - b'A')
                    } else {
                        return Err(crate::i18n::tf!("{t} isn't a character: use a letter (A is the first), a number (0 is the first) or _ for blank."));
                    };
                    if index >= chars {
                        return Err(crate::i18n::tf!("{t} is past the {chars} characters there are."));
                    }
                    Some(index)
                }
            };
            out[at / width].push(cell);
        }
    }
    Ok(out)
}

/// A frame's pixels, row by row, 1 for ink: `width` characters across and as many down as the sequence has lines.
pub fn frame_pixels(frame: &[Option<usize>], width: usize, bytes: &[u8]) -> Vec<bool> {
    let width = width.max(1);
    let high = frame.len() / width;
    let mut pixels = vec![false; width * 8 * high * 8];
    for (cell, item) in frame.iter().enumerate() {
        let Some(rows) = item.and_then(|n| bytes.get(n * 8..n * 8 + 8)) else { continue };
        let (cx, cy) = (cell % width, cell / width);
        for (y, byte) in rows.iter().enumerate() {
            for x in 0..8 {
                pixels[(cy * 8 + y) * width * 8 + cx * 8 + x] = byte >> (7 - x) & 1 == 1;
            }
        }
    }
    pixels
}

/// What's on the screen for a frame: as it is, or with OVER 1, XORed with what was there (a pattern of stripes, so
/// that the effect shows).
pub fn screen(pixels: &[bool], width: usize, over: bool) -> Vec<bool> {
    if !over {
        return pixels.to_vec();
    }
    let across = width.max(1) * 8;
    pixels.iter().enumerate().map(|(i, p)| *p ^ (((i % across) + (i / across)) % 4 < 2)).collect()
}

/// A Spectrum colour (0 black, 1 blue, 2 red, 3 magenta, 4 green, 5 cyan, 6 yellow, 7 white), dull or bright.
pub fn colour(n: u8, bright: bool) -> Color32 {
    let level = if bright { 255 } else { 205 };
    let on = |bit: u8| if n >> bit & 1 == 1 { level } else { 0 };
    Color32::from_rgb(on(1), on(2), on(0))
}

pub const COLOUR_NAMES: [&str; 8] = ["Black", "Blue", "Red", "Magenta", "Green", "Cyan", "Yellow", "White"];

// ---------- Tapes ----------

/// A TAP file with one CODE block: the header (type 3, the name, the length, the address) and the data.
pub fn tap_code(name: &str, address: u16, data: &[u8]) -> Vec<u8> {
    let mut title: Vec<u8> = name.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c as u8 } else { b'?' }).take(10).collect();
    title.resize(10, b' ');
    let mut header = vec![3u8];
    header.extend(title);
    header.extend((data.len() as u16).to_le_bytes());
    header.extend(address.to_le_bytes());
    header.extend(32768u16.to_le_bytes());
    let mut out = crate::basic::tap_block(0x00, &header);
    out.extend(crate::basic::tap_block(0xFF, data));
    out
}

/// A CODE block read from a tape: its name, address and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub name: String,
    pub address: u16,
    pub bytes: Vec<u8>,
}

/// The CODE blocks of a TAP or TZX tape, each with the header before it.
pub fn tap_codes(tape: &[u8]) -> Vec<Code> {
    let (blocks, _) = crate::basic::tape_blocks(tape);
    let mut header: Option<&[u8]> = None;
    let mut out = Vec::new();
    for block in blocks {
        if block.len() < 2 {
            continue;
        }
        let (flag, body) = (block[0], &block[1..block.len() - 1]);
        if flag == 0 && body.len() == 17 {
            header = Some(body);
            continue;
        }
        if let Some(h) = header.take()
            && h[0] == 3
        {
            let length = usize::from(u16::from_le_bytes([h[11], h[12]]));
            out.push(Code { name: String::from_utf8_lossy(&h[1..11]).trim_end().to_string(), address: u16::from_le_bytes([h[13], h[14]]), bytes: body[..length.min(body.len())].to_vec() });
        }
    }
    out
}

// ---------- The editor's side ----------

/// Whether a file name is a raw UDG file by its ending.
pub fn is_udg_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("udg"))
}

/// How a file's bytes are best taken: whole sets (with less than a character over) when it's 768 bytes or more and
/// isn't named `.udg`, else UDGs.
pub fn guess_layout(name: &str, len: usize) -> Layout {
    if !is_udg_name(name) && len >= SET_BYTES && len % SET_BYTES < 8 { Layout::Sets } else { Layout::Udgs }
}

/// An editor for the bytes of a raw file: 8 bytes a character, the rest kept to be saved back as it was. `address`
/// is where it loads (65368 for UDGs if the file doesn't say).
pub fn editor_from(path: Option<&Path>, bytes: &[u8], address: Option<u16>, layout: Layout, name: &str) -> Result<Editor, String> {
    if bytes.len() < 8 {
        return Err(crate::i18n::tr("A UDG or font file needs at least 8 bytes, a character.").into());
    }
    let whole = bytes.len() / 8 * 8;
    let mut editor = Editor::new(Kind::Characters);
    editor.sheet = Sheet::from_bytes(Kind::Characters, &bytes[..whole]);
    editor.label = if layout == Layout::Sets { "font" } else { "udgs" }.into();
    let default = address.unwrap_or(if layout == Layout::Sets { font_address(bytes.len()) } else { UDG_ADDRESS });
    let name = if name.is_empty() { editor.label.clone() } else { name.to_string() };
    editor.zx = Some(Box::new(ZxFile { path: path.map(Path::to_path_buf), layout, set: 0, spare: bytes[whole..].to_vec(), address: default, name, saved: bytes.to_vec(), anim: Anim::default() }));
    Ok(editor)
}

impl Editor {
    /// The raw file's bytes as they'd be saved: the characters, then what was left over.
    pub fn zx_bytes(&self) -> Vec<u8> {
        let mut bytes = self.sheet.to_bytes();
        if let Some(zx) = &self.zx {
            bytes.extend_from_slice(&zx.spare);
        }
        bytes
    }

    /// Whether a raw Spectrum file has changes not yet saved.
    pub fn zx_modified(&self) -> bool {
        self.zx.as_ref().is_some_and(|zx| zx.saved != self.zx_bytes())
    }

    /// The bytes as a TAP with one CODE block, at the editor's address.
    pub fn zx_tap(&self) -> Option<Vec<u8>> {
        let zx = self.zx.as_ref()?;
        Some(tap_code(&zx.name, zx.address, &self.zx_bytes()))
    }

    /// Notes the bytes as saved (to the file, if it's a raw file).
    pub fn zx_saved(&mut self, path: Option<&Path>) {
        let bytes = self.zx_bytes();
        if let Some(zx) = &mut self.zx {
            zx.saved = bytes;
            if let Some(path) = path {
                zx.path = Some(path.to_path_buf());
            }
        }
    }
}

/// What the editor shows of a Spectrum file beside the list: the layout, the set, the address, and the animation. Returns
/// true if the user asked to save.
pub fn draw_panel(ui: &mut Ui, editor: &mut Editor) -> bool {
    let chars = editor.sheet.items.len();
    let modified = editor.zx_modified();
    let bytes = editor.sheet.to_bytes();
    let Some(zx) = editor.zx.as_mut() else { return false };
    let mut save = false;
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        let place = zx.path.as_ref().map_or_else(|| crate::i18n::tr("a new file").to_string(), |p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        ui.label(egui::RichText::new(crate::i18n::tf!("ZX Spectrum raw file: {place}{}", if modified { " *" } else { "" })).strong());
        ui.label(crate::i18n::tf!("{} bytes, {chars} characters{}", chars * 8 + zx.spare.len(), if zx.spare.is_empty() { String::new() } else { crate::i18n::tf!(", {} spare", zx.spare.len()) }));
        if ui.add_enabled(modified && zx.path.is_some(), egui::Button::new(crate::i18n::tr("Save"))).on_hover_text(crate::i18n::tr("Writes the bytes back to the file, nothing else (Ctrl+S)")).clicked() {
            save = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Taken as"));
        let before = zx.layout;
        ui.selectable_value(&mut zx.layout, Layout::Udgs, crate::i18n::tr("UDGs (A first)")).on_hover_text(crate::i18n::tr("8 bytes a UDG, as many as the file holds; 21 fill the Spectrum's UDG area"));
        ui.selectable_value(&mut zx.layout, Layout::Sets, crate::i18n::tr("Character sets (CHR$ 32 first)")).on_hover_text(crate::i18n::tr("768 bytes a set, 96 characters, one set after another"));
        if zx.layout != before {
            // The usual address of the other kind, if this was the usual one.
            let font = font_address(zx.saved.len());
            let (old, new) = if zx.layout == Layout::Sets { (UDG_ADDRESS, font) } else { (font, UDG_ADDRESS) };
            if zx.address == old {
                zx.address = new;
            }
        }
        if zx.layout == Layout::Sets {
            let sets = zx.sets(chars);
            zx.set = zx.set.min(sets - 1);
            ui.label(crate::i18n::tr("Set"));
            for set in 0..sets.min(12) {
                ui.selectable_value(&mut zx.set, set, (set + 1).to_string());
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Loads at"));
        ui.add(egui::DragValue::new(&mut zx.address).speed(1.0)).on_hover_text(crate::i18n::tr("Where the first character goes in memory: 65368 for UDGs. Kept with the editor, and written in a TAP; the file itself has no address"));
        ui.label(format!("(${:04X})", zx.address));
        if zx.layout == Layout::Sets {
            let at = zx.set_address(zx.set);
            ui.label(crate::i18n::tf!("this set at {at}, CHARS = {}", at.wrapping_sub(256)));
        } else if zx.address == UDG_ADDRESS {
            ui.label(crate::i18n::tr("USR \"A\""));
        } else {
            ui.label(crate::i18n::tf!("USR \"A\" is {UDG_ADDRESS}"));
        }
        ui.label(crate::i18n::tr("TAP name"));
        ui.add(egui::TextEdit::singleline(&mut zx.name).desired_width(90.0).char_limit(10));
    });
    animation(ui, zx, chars, &bytes);
    save
}

fn animation(ui: &mut Ui, zx: &mut ZxFile, chars: usize, bytes: &[u8]) {
    let anim = &mut zx.anim;
    egui::CollapsingHeader::new(crate::i18n::tr("Animation preview")).id_salt("zx-anim").default_open(!anim.text.is_empty()).show(ui, |ui| {
        ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
        ui.label(egui::RichText::new(crate::i18n::tr("A row of a frame on each line, the frames across; _ is blank")).size(11.5).color(crate::theme::text_dim()));
        ui.add(egui::TextEdit::multiline(&mut anim.text).desired_rows(2).desired_width(200.0).font(egui::TextStyle::Monospace).hint_text("A B D F")).on_hover_text(crate::i18n::tr("One line for each row of a frame, a letter (A is the first), a number or _ for blank for each character; the frames run across. \"A B D F\" over \"_ C E G\" is four frames of two characters tall."));
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("Characters wide"));
            ui.add(egui::DragValue::new(&mut anim.width).range(1..=8));
            ui.label(crate::i18n::tr("Frames a second"));
            ui.add(egui::DragValue::new(&mut anim.rate).range(0.2..=50.0).speed(0.1));
            ui.checkbox(&mut anim.bright, crate::i18n::tr("BRIGHT"));
            ui.checkbox(&mut anim.over, crate::i18n::tr("OVER 1")).on_hover_text(crate::i18n::tr("Each frame is XORed onto the screen, as a game draws and rubs out; the stripes behind show it"));
        });
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [(crate::i18n::tr("INK"), &mut anim.ink), (crate::i18n::tr("PAPER"), &mut anim.paper)] {
                ui.label(label);
                egui::ComboBox::from_id_salt(format!("zx-anim-{label}")).selected_text(crate::i18n::tr(COLOUR_NAMES[usize::from(*value & 7)])).width(80.0).show_ui(ui, |ui| {
                    for n in 0..8u8 {
                        ui.selectable_value(value, n, crate::i18n::tr(COLOUR_NAMES[usize::from(n)]));
                    }
                });
            }
        });
        });
        let list = match frames(&anim.text, anim.width, chars) {
            Ok(list) => list,
            Err(why) => {
                ui.label(egui::RichText::new(why).color(crate::theme::rainbow_mistake()));
                return;
            }
        };
        if list.is_empty() {
            return;
        }
        ui.vertical(|ui| {
        let now = ui.input(|i| i.time);
        if anim.playing && now - anim.changed >= 1.0 / f64::from(anim.rate.max(0.2)) {
            anim.frame += 1;
            anim.changed = now;
        }
        anim.frame %= list.len();
        ui.horizontal(|ui| {
            if ui.button(if anim.playing { crate::i18n::tr("Stop") } else { crate::i18n::tr("Play") }).clicked() {
                anim.playing = !anim.playing;
                anim.changed = now;
            }
            if ui.button("\u{23EE}").clicked() {
                anim.frame = (anim.frame + list.len() - 1) % list.len();
            }
            if ui.button("\u{23ED}").clicked() {
                anim.frame = (anim.frame + 1) % list.len();
            }
            ui.label(crate::i18n::tf!("Frame {} of {}", anim.frame + 1, list.len()));
        });
        let pixels = screen(&frame_pixels(&list[anim.frame], anim.width, bytes), anim.width, anim.over);
        let across = anim.width.max(1) * 8;
        let high = pixels.len() / across;
        let cell = (96.0 / across.max(high) as f32).clamp(2.0, 6.0);
        let (rect, _) = ui.allocate_exact_size(vec2(across as f32 * cell, high as f32 * cell), Sense::hover());
        let (ink, paper) = (colour(anim.ink, anim.bright), colour(anim.paper, anim.bright));
        ui.painter().rect_filled(rect, 0.0, paper);
        for (i, on) in pixels.iter().enumerate() {
            if *on {
                let at = rect.min + vec2((i % across) as f32 * cell, (i / across) as f32 * cell);
                ui.painter().rect_filled(egui::Rect::from_min_size(at, vec2(cell, cell)), 0.0, ink);
            }
        }
        if anim.playing {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(20));
        }
        });
        });
    });
}

// ---------- Settings kept beside the file ----------

/// Where a file's sequence and colours are kept, in a folder of Limoniter's own.
pub fn settings_file(root: &Path, file: &Path) -> PathBuf {
    crate::history_file::file_for(root, file).with_extension("udgseq")
}

/// Reads what was kept for a file.
pub fn recall(root: &Path, file: &Path) -> Option<Anim> {
    std::fs::read_to_string(settings_file(root, file)).ok().map(|t| Anim::from_text(&t))
}

/// Keeps a file's sequence and colours, unless there's nothing to keep.
pub fn keep(root: &Path, file: &Path, anim: &Anim) {
    let path = settings_file(root, file);
    if anim.text.trim().is_empty() && !path.exists() {
        return;
    }
    if std::fs::create_dir_all(root).is_ok() {
        let _ = std::fs::write(path, anim.to_text());
    }
}

// ---------- File properties ----------

/// What File properties says of a `.udg` file.
pub fn report(path: &Path, name: &str) -> Option<crate::image_meta::Report> {
    use crate::i18n::{tf, tr};
    if !is_udg_name(name) {
        return None;
    }
    let bytes = std::fs::read(path).ok().filter(|b| b.len() <= 1 << 20)?;
    let chars = bytes.len() / 8;
    let summary = vec![
        (tr("Format").to_string(), tr("ZX Spectrum UDGs (raw)").to_string()),
        (tr("Characters").to_string(), if chars == 21 { tr("21, A to U").to_string() } else { chars.to_string() }),
        (tr("Bytes").to_string(), bytes.len().to_string()),
        (tr("Loads at").to_string(), tf!("{UDG_ADDRESS} (USR \"A\"), unless a program moves them")),
    ];
    let mut rows = summary.clone();
    if !bytes.len().is_multiple_of(8) {
        rows.push((tr("Spare bytes").to_string(), tf!("{} after the last whole character", bytes.len() % 8)));
    }
    Some(crate::image_meta::Report { summary, sections: vec![crate::image_meta::Section { title: tr("ZX Spectrum UDGs (raw)").to_string(), rows, tables: Vec::new() }], ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 37 + 11) as u8).collect()
    }

    #[test]
    fn a_udg_file_of_any_length_reads_and_saves_back_byte_for_byte() {
        for len in [168, 8, 24, 96, 169, 175, 2306] {
            let bytes = pattern(len);
            let editor = editor_from(None, &bytes, None, Layout::Udgs, "x").unwrap();
            assert_eq!(editor.sheet.items.len(), len / 8);
            assert_eq!(editor.zx_bytes(), bytes, "{len} bytes");
            assert!(!editor.zx_modified());
        }
    }

    #[test]
    fn drawing_marks_it_modified_and_saving_clears_it() {
        let mut editor = editor_from(None, &pattern(168), None, Layout::Udgs, "x").unwrap();
        editor.sheet.items[2][0] ^= 1;
        assert!(editor.zx_modified());
        assert_eq!(editor.zx_bytes().len(), 168);
        editor.zx_saved(None);
        assert!(!editor.zx_modified());
    }

    #[test]
    fn a_three_set_file_reads_as_sets_with_its_spare_bytes() {
        let bytes = pattern(2306);
        assert_eq!(guess_layout("viscode1.bin", 2306), Layout::Sets);
        assert_eq!(guess_layout("a.udg", 2306), Layout::Udgs);
        assert_eq!(guess_layout("viscode5.bin", 168), Layout::Udgs);
        let editor = editor_from(None, &bytes, Some(62464), Layout::Sets, "viscode1").unwrap();
        let zx = editor.zx.as_ref().unwrap();
        assert_eq!(editor.sheet.items.len(), 288);
        assert_eq!(zx.sets(288), 3);
        assert_eq!(zx.spare, bytes[2304..]);
        assert_eq!(zx.set_address(1), 63232);
        assert_eq!(zx.set_address(2), 64000);
        assert_eq!(zx.set_address(2).wrapping_sub(256), 63744);
        assert_eq!(zx.shown(288), 0..96);
        assert_eq!(editor.zx_bytes(), bytes);
    }

    #[test]
    fn a_tap_carries_the_code_and_its_address() {
        let bytes = pattern(168);
        let tap = tap_code("viscode5", 65368, &bytes);
        let codes = tap_codes(&tap);
        assert_eq!(codes, vec![Code { name: "viscode5".into(), address: 65368, bytes: bytes.clone() }]);
        // The header block is 19 bytes (17 and a flag and a checksum) and its length word 2 more.
        assert_eq!(tap.len(), 21 + 2 + 168 + 2);
        let again = editor_from(None, &codes[0].bytes, Some(codes[0].address), Layout::Udgs, &codes[0].name).unwrap();
        assert_eq!(again.zx.as_ref().unwrap().address, 65368);
        assert_eq!(again.zx_tap().unwrap(), tap);
    }

    #[test]
    fn the_file_type_is_told_by_its_name() {
        assert!(is_udg_name("A.UDG"));
        assert!(is_udg_name("game.udg"));
        assert!(!is_udg_name("game.bin"));
    }

    #[test]
    fn sequences_are_frames_across_and_rows_down() {
        let list = frames("A B D F\n_ C E G", 1, 21).unwrap();
        assert_eq!(list, vec![vec![Some(0), None], vec![Some(1), Some(2)], vec![Some(3), Some(4)], vec![Some(5), Some(6)]]);
        assert!(frames("A B\nC", 1, 21).is_err());
        assert!(frames("A Z", 1, 21).is_err());
        assert!(frames("A B C", 2, 21).is_err());
        let wide = frames("A B C D", 2, 21).unwrap();
        assert_eq!(wide.len(), 2);
        assert_eq!(wide[1], vec![Some(2), Some(3)]);
        assert_eq!(frames("0 3", 1, 21).unwrap(), vec![vec![Some(0)], vec![Some(3)]]);
    }

    #[test]
    fn frames_are_drawn_and_over_xors_them() {
        let bytes = [0x80, 0, 0, 0, 0, 0, 0, 0x01];
        let pixels = frame_pixels(&[Some(0)], 1, &bytes);
        assert!(pixels[0] && pixels[63] && pixels.iter().filter(|p| **p).count() == 2);
        assert_eq!(screen(&pixels, 1, false), pixels);
        let xor = screen(&pixels, 1, true);
        // Stripes behind: pixel 0 is in a stripe, so the ink turns it off; (2, 0) isn't, and stays off.
        assert!(!xor[0] && !xor[2]);
        // Drawn twice it's back as it was.
        let twice: Vec<bool> = xor.iter().zip(&pixels).map(|(a, b)| a ^ b).collect();
        assert_eq!(twice, screen(&[false; 64], 1, true));
    }

    #[test]
    fn the_sequence_settings_are_kept_and_read_back() {
        let anim = Anim { text: "A B\n_ C".into(), width: 1, rate: 8.0, ink: 2, paper: 6, bright: true, over: true, ..Anim::default() };
        let back = Anim::from_text(&anim.to_text());
        assert_eq!(back, anim);
        let folder = std::env::temp_dir().join(format!("limoniter-udgseq-{}", std::process::id()));
        keep(&folder, Path::new("/x/y.udg"), &anim);
        assert_eq!(recall(&folder, Path::new("/x/y.udg")), Some(anim));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_users_tape_recovery_files_read_when_they_are_there() {
        let folder = Path::new("/mnt/h/visitor");
        let windows = Path::new("H:\\visitor");
        let folder = if folder.is_dir() { folder } else { windows };
        let Ok(udgs) = std::fs::read(folder.join("rebuilt").join("viscode5.bin")) else { return };
        assert_eq!(udgs.len() % 8, 0);
        let editor = editor_from(None, &udgs, None, guess_layout("viscode5.bin", udgs.len()), "viscode5").unwrap();
        assert_eq!(editor.zx_bytes(), udgs);
        if let Ok(tape) = std::fs::read(folder.join("rebuilt").join("viscode5.tap")) {
            let codes = tap_codes(&tape);
            assert_eq!(codes.len(), 1);
            assert_eq!(codes[0].address, 65368);
            assert_eq!(codes[0].bytes, udgs);
        }
        if let Ok(sets) = std::fs::read(folder.join("viscode1.bin")) {
            let layout = guess_layout("viscode1.bin", sets.len());
            let editor = editor_from(None, &sets, Some(62464), layout, "viscode1").unwrap();
            assert_eq!(editor.zx_bytes(), sets);
            if sets.len() == 2306 {
                assert_eq!(layout, Layout::Sets);
                assert_eq!(editor.zx.as_ref().unwrap().sets(editor.sheet.items.len()), 3);
            }
        }
    }

    #[test]
    fn a_font_with_no_address_goes_below_the_udgs_not_into_rom() {
        assert_eq!(font_address(768), 64600, "one set ends just below USR \"A\"");
        assert_eq!(font_address(2306), 63062, "three sets and their spare bytes all fit");
        let editor = editor_from(None, &[0u8; 768], None, Layout::Sets, "font").unwrap();
        assert_eq!(editor.zx.as_ref().unwrap().address, 64600);
        let editor = editor_from(None, &[0u8; 168], None, Layout::Udgs, "udgs").unwrap();
        assert_eq!(editor.zx.as_ref().unwrap().address, 65368);
    }

}

//! The window's side of Edit as text: a stretch of bytes in a binary file (a demo's scroll text) opened as a text tab of
//! its own, which keeps to the stretch's rules and is written back into the binary, as one Undo there, and nothing
//! else of the binary is touched. The finding and the rules are in `text_block`.

use super::*;
use crate::text_block::{self, Block, Coding, End, Found, Pad};
use std::time::{Duration, Instant};

/// Files this big and bigger are left to the hex view as they are.
const LARGE_FILE: usize = 64 * 1024 * 1024;
/// How far either side of the cursor a text block is looked for.
const LOOK_AROUND: usize = 64 * 1024;
/// The most bytes a block may be.
const MOST_BLOCK: usize = 1 << 20;
/// How long a note on the bar stays.
const NOTE_FOR: Duration = Duration::from_secs(5);

/// A checksum the binary has that the write-back may have made wrong, with the fix Limoniter already has for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fix {
    Rom(crate::binary_tools::Rom),
    BootBlock,
}

/// What a text tab of a block keeps besides its text.
pub(super) struct BlockTab {
    /// The binary's tab, by its number, and its name.
    pub source: u64,
    pub file_name: String,
    pub block: Block,
    /// The ways of reading it worth offering, best first.
    pub suggested: Vec<Coding>,
    /// The text, and where the cursor was, the last time it kept to the rules.
    good: Vec<String>,
    good_caret: usize,
    seen: u64,
    /// Where the cursor was last looked at, to keep `good_caret` up to date as it moves.
    caret_seen: (usize, usize),
    note: Option<(String, Instant)>,
    /// A checksum that may now need fixing, and how it was said.
    pub fix: Option<(Fix, String)>,
}

impl BlockTab {
    pub fn wraps(&self) -> bool {
        self.block.rules.wraps()
    }

    fn say(&mut self, note: String) {
        self.note = Some((note, Instant::now()));
    }

    #[cfg(test)]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(|(note, _)| note.as_str())
    }
}

/// The box asking which bytes to edit, and how they're read.
pub(super) struct BlockAsk {
    pub(super) source: u64,
    name: String,
    pub(super) start: String,
    pub(super) len: String,
    file_coding: Coding,
    pub(super) coding: Coding,
    choices: Vec<Coding>,
    /// The person chose the way of reading, so working out a better one doesn't change it.
    chosen: bool,
    worked_for: (String, String),
    pub(super) found: Option<Found>,
    preview: String,
    problem: String,
}

fn join(lines: &[String]) -> String {
    lines.join("\n")
}

fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

fn text_of(doc: &Document) -> String {
    join(&doc.text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>())
}

/// A place in the text as a count of characters from its start, from a line and a column.
fn flat_place(lines: &[String], line: usize, col: usize) -> usize {
    lines.iter().take(line).map(|l| l.chars().count() + 1).sum::<usize>() + col
}

fn line_and_column(text: &str, flat: usize) -> (usize, usize) {
    let (mut line, mut col) = (0, 0);
    for c in text.chars().take(flat) {
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// The bytes round a place, for finding in: where they start, and them.
fn window(doc: &Document, around: usize) -> (usize, Vec<u8>) {
    let low = around.saturating_sub(LOOK_AROUND);
    let high = (around + LOOK_AROUND).min(doc.hex.len());
    (low, doc.hex.read(low, high.saturating_sub(low)))
}

fn file_coding_of(doc: &Document) -> Coding {
    if doc.hex.ebcdic {
        return Coding::Set { charset: charset::known("ebcdic-037"), state: 0 };
    }
    Coding::of_file(doc.text.format.charset, doc.text.format.state)
}

fn put_caret(doc: &mut Document, text: &str, flat: usize) {
    let (line, col) = line_and_column(text, flat);
    doc.text.caret_line = line;
    doc.text.caret_col = col;
    doc.text.anchor_line = line;
    doc.text.anchor_col = col;
}

impl Limoniter {
    /// Select text block: the block the cursor is in, grown over what reads as text up to its end marker.
    pub(super) fn block_select(&mut self) {
        let doc = &mut self.docs[self.active];
        if !doc.hex_mode {
            return;
        }
        if doc.hex.len() >= LARGE_FILE {
            self.print_status = crate::i18n::tr("Text blocks aren't found in files of 64 MB and more.").to_string();
            return;
        }
        let coding = file_coding_of(doc);
        let (low, bytes) = window(doc, doc.hex.caret);
        match text_block::find_block(&bytes, doc.hex.caret.saturating_sub(low), &coding) {
            Some(found) => {
                let start = low + found.start;
                doc.hex.anchor = start;
                doc.hex.caret = start + found.len;
                doc.hex.reveal = true;
                let (len, how) = (found.len, found.end.describe());
                self.print_status = crate::i18n::tf!("Text block of {len} bytes at ${start:X}, {how}.");
            }
            None => self.print_status = crate::i18n::tr("No text found at the cursor.").to_string(),
        }
    }

    /// Edit as text: opens the box with the selection, or the block found at the cursor, to adjust and confirm.
    pub(super) fn block_ask_open(&mut self) {
        let doc = &self.docs[self.active];
        if !doc.hex_mode || doc.block.is_some() {
            return;
        }
        if doc.hex.len() >= LARGE_FILE {
            self.message("Edit as text", crate::i18n::tr("Edit as text isn't offered for files of 64 MB and more.").into());
            return;
        }
        let file_coding = file_coding_of(doc);
        let (start, len) = if doc.hex.has_selection() {
            (doc.hex.caret.min(doc.hex.anchor), doc.hex.caret.abs_diff(doc.hex.anchor))
        } else {
            let (low, bytes) = window(doc, doc.hex.caret);
            match text_block::find_block(&bytes, doc.hex.caret.saturating_sub(low), &file_coding) {
                Some(found) => (low + found.start, found.len),
                None => {
                    self.message("Edit as text", crate::i18n::tr("There's no text under the cursor. Select the bytes to edit, then choose Edit as text again.").into());
                    return;
                }
            }
        };
        let mut ask = BlockAsk {
            source: doc.id,
            name: doc.name(),
            start: format!("0x{start:X}"),
            len: len.to_string(),
            file_coding,
            coding: file_coding,
            choices: Vec::new(),
            chosen: false,
            worked_for: (String::new(), String::new()),
            found: None,
            preview: String::new(),
            problem: String::new(),
        };
        Self::block_ask_work(doc, &mut ask);
        self.block_ask = Some(Box::new(ask));
    }

    /// Works out what the box's fields mean: the block, how it ends, how it's best read, and a taste of its text.
    pub(super) fn block_ask_work(doc: &Document, ask: &mut BlockAsk) {
        ask.worked_for = (ask.start.clone(), ask.len.clone());
        ask.found = None;
        ask.preview.clear();
        ask.problem.clear();
        let (Some(start), Some(len)) = (hex_buffer::parse_number(&ask.start), hex_buffer::parse_number(&ask.len)) else {
            ask.problem = crate::i18n::tr("Give the start and the length as numbers, in decimal or as 0x and hex.").to_string();
            return;
        };
        if len == 0 || len > MOST_BLOCK || start.checked_add(len).is_none_or(|end| end > doc.hex.len()) {
            ask.problem = crate::i18n::tf!("The block has to be inside the file, and from 1 to {MOST_BLOCK} bytes long.");
            return;
        }
        // The block, and the byte after it, which may be its end marker.
        let bytes = doc.hex.read(start, (len + 1).min(doc.hex.len() - start));
        ask.choices = text_block::suggestions(&bytes[..len], ask.file_coding);
        if !ask.chosen || !ask.choices.contains(&ask.coding) {
            ask.coding = ask.choices[0];
        }
        let Some(found) = text_block::shape(&bytes, 0, len, &ask.coding) else { return };
        match Block::open(&bytes, found, ask.coding) {
            Some((block, text)) => {
                let shown: String = text.chars().take(160).collect();
                let more = if text.chars().count() > 160 { "\u{2026}" } else { "" };
                let room = block.len.saturating_sub(block.rules.used(&text));
                ask.preview = format!("{}{more}  ({})", shown.replace('\n', " \u{21B5} "), crate::i18n::tf!("{room} bytes of room"));
                ask.found = Some(Found { start, ..found });
            }
            None => ask.problem = crate::i18n::tr("That stretch can't be read as text.").to_string(),
        }
    }

    /// The box asking which bytes to edit as text.
    pub(super) fn block_ask_box(&mut self, ctx: &egui::Context) {
        use crate::i18n::{tf, tr};
        let Some(mut ask) = self.block_ask.take() else { return };
        let Some(source) = self.docs.iter().position(|d| d.id == ask.source) else { return };
        if (ask.start.clone(), ask.len.clone()) != ask.worked_for {
            Self::block_ask_work(&self.docs[source], &mut ask);
        }
        let (mut go, mut cancel, mut select) = (false, false, false);
        let mut open = true;
        crate::fit::Dialog::new(tr("Edit as text")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.label(tf!("The bytes of {} to edit as a text tab of their own. Nothing else of the file can change.", ask.name));
            egui::Grid::new("block-ask-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Start (byte number)"));
                ui.text_edit_singleline(&mut ask.start);
                ui.end_row();
                ui.label(tr("Length in bytes"));
                ui.text_edit_singleline(&mut ask.len);
                ui.end_row();
                ui.label(tr("Letters stored as"));
                if let Some(new) = coding_combo(ui, "block-ask-coding", &ask.coding, &ask.choices) {
                    ask.coding = new;
                    ask.chosen = true;
                    ask.worked_for.0.clear();
                }
                ui.end_row();
            });
            if let Some(found) = ask.found {
                ui.label(tf!("{} bytes at ${:X}, {}.", found.len, found.start, found.end.describe()));
                ui.label(egui::RichText::new(&ask.preview).monospace().color(theme::text_dim()));
            } else if !ask.problem.is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, &ask.problem);
            }
            ui.horizontal(|ui| {
                go = ui.add_enabled(ask.found.is_some(), egui::Button::new(tr("Edit as text"))).clicked();
                select = ui.add_enabled(ask.found.is_some(), egui::Button::new(tr("Just select it"))).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go && let Some(found) = ask.found {
            self.block_open_tab(source, found, ask.coding);
        } else if select && let Some(found) = ask.found {
            let hex = &mut self.docs[source].hex;
            hex.anchor = found.start;
            hex.caret = found.start + found.len;
            hex.reveal = true;
        } else if open && !cancel {
            self.block_ask = Some(ask);
        }
    }

    /// Opens a block of `source`'s bytes as a text tab. One that's open already is shown.
    pub(super) fn block_open_tab(&mut self, source: usize, found: Found, coding: Coding) {
        let (id, file_name) = (self.docs[source].id, self.docs[source].name());
        if let Some(existing) = self.docs.iter().position(|d| d.block.as_ref().is_some_and(|b| b.source == id && b.block.start == found.start && b.block.len == found.len)) {
            self.active = existing;
            self.pending_focus = true;
            return;
        }
        // The block and its end marker, read from the file and looked at on their own.
        let take = found.len + usize::from(matches!(found.end, End::Byte(_)));
        let bytes = self.docs[source].hex.read(found.start, take);
        let Some((mut block, text)) = Block::open(&bytes, Found { start: 0, ..found }, coding) else { return };
        block.start = found.start;
        let suggested = text_block::suggestions(&bytes[..found.len], file_coding_of(&self.docs[source]));
        let start = found.start;
        let mut doc = Document::new(crate::i18n::tf!("Text at ${start:X} in {file_name}"));
        let lines = lines_of(&text);
        doc.text.set_content(lines.clone());
        let seen = doc.text.version();
        doc.block = Some(Box::new(BlockTab { source: id, file_name, block, suggested, good: lines, good_caret: 0, seen, caret_seen: (0, 0), note: None, fix: None }));
        if self.no_file() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// Writes the block's text into the binary's bytes, as one Undo there, if the binary is as it was when the block was
    /// last read. The binary isn't saved to disk.
    pub(super) fn block_save(&mut self, index: usize) -> bool {
        use crate::i18n::tf;
        let Some(tab) = self.docs[index].block.as_deref() else { return false };
        let (source_id, name) = (tab.source, tab.file_name.clone());
        let text = text_of(&self.docs[index]);
        let Some(source) = self.docs.iter().position(|d| d.id == source_id) else {
            self.message("Save", tf!("{name} isn't open any more, so there's nowhere to put the text. Open it again and choose Edit as text."));
            return false;
        };
        let tab = self.docs[index].block.as_deref().expect("a block");
        let (start, known, len) = (tab.block.start, tab.block.known.len(), tab.block.len);
        let current = if start + known <= self.docs[source].hex.len() { self.docs[source].hex.read(start, known) } else { Vec::new() };
        if current != tab.block.known {
            self.message("Save", tf!("{name} has changed where this text is since it was opened, so nothing was written. Close this tab and choose Edit as text again to start from what's there now."));
            return false;
        }
        let bytes = match tab.block.to_bytes(&text) {
            Ok(bytes) => bytes,
            Err(text_block::Refusal::TooLong(over)) => {
                self.message("Save", tf!("The text is {over} bytes too long for the room in the file, so nothing was written."));
                return false;
            }
        };
        let end_marker = if let End::Byte(b) = tab.block.end { Some(b) } else { None };
        if current[..len] != bytes[..] {
            self.docs[source].hex.rewrite(&[(start, len, &bytes)], false);
        }
        let mut known_now = bytes;
        known_now.extend(end_marker);
        let fix = self.block_checksum_check(source, start);
        let doc = &mut self.docs[index];
        doc.text.mark_saved();
        let tab = doc.block.as_deref_mut().expect("a block");
        tab.block.known = known_now;
        tab.fix = fix;
        tab.say(tf!("Written into {name}. The file isn't saved to disk until you save it."));
        true
    }

    /// Whether writing the block has left a checksum wrong that Limoniter knows how to fix.
    pub(super) fn block_checksum_check(&self, source: usize, start: usize) -> Option<(Fix, String)> {
        use crate::i18n::tf;
        let hex = &self.docs[source].hex;
        if hex.len() > 32 * 1024 * 1024 {
            return None;
        }
        let bytes = hex.bytes();
        if let Some(rom) = crate::binary_tools::rom_kind(&bytes)
            && let Some((has, right)) = crate::binary_tools::rom_checksum(&bytes, rom)
            && has != right
        {
            return Some((Fix::Rom(rom), tf!("The ROM's checksum is {has} and should now be {right}.")));
        }
        if start < crate::amiga_bootdisk::BOOT_BYTES && bytes.len() >= crate::amiga_bootdisk::BOOT_BYTES && bytes.starts_with(b"DOS") {
            let right = crate::amiga_bootdisk::checksum(&bytes);
            let has = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            if has != right {
                return Some((Fix::BootBlock, tf!("The Amiga boot block's checksum is {has:08X} and should now be {right:08X}, or the disk may not boot.")));
            }
        }
        None
    }

    /// Puts a checksum right in the binary, as one Undo there.
    pub(super) fn block_fix_checksum(&mut self, index: usize) {
        let Some((fix, _)) = self.docs[index].block.as_deref().and_then(|t| t.fix.clone()) else { return };
        let source_id = self.docs[index].block.as_deref().map_or(0, |t| t.source);
        let Some(source) = self.docs.iter().position(|d| d.id == source_id) else { return };
        let before = self.docs[source].hex.bytes();
        let mut after = before.clone();
        match fix {
            Fix::Rom(rom) => {
                crate::binary_tools::fix_rom_checksum(&mut after, rom);
            }
            Fix::BootBlock => {
                let sum = crate::amiga_bootdisk::checksum(&after);
                after[4..8].copy_from_slice(&sum.to_be_bytes());
            }
        }
        // Only the bytes that differ are rewritten, in their runs.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < before.len() {
            if before[i] != after[i] {
                let from = i;
                while i < before.len() && before[i] != after[i] {
                    i += 1;
                }
                runs.push((from, i));
            } else {
                i += 1;
            }
        }
        let splices: Vec<(usize, usize, &[u8])> = runs.iter().map(|&(from, to)| (from, to - from, &after[from..to])).collect();
        self.docs[source].hex.rewrite(&splices, false);
        if let Some(tab) = self.docs[index].block.as_deref_mut() {
            tab.fix = None;
            tab.say(crate::i18n::tr("The checksum is put right in the file.").to_string());
        }
    }

    /// Keeps the text to the block's rules after an edit, and draws the bar above the text.
    pub(super) fn block_bar(&mut self, ui: &mut Ui) {
        use crate::i18n::{tf, tr};
        let index = self.active;
        if self.docs[index].block.is_none() {
            return;
        }
        enforce(&mut self.docs[index]);
        let mut act = None;
        let doc = &mut self.docs[index];
        let text = text_of(doc);
        let tab = doc.block.as_deref_mut().expect("a block");
        if tab.note.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTE_FOR) {
            tab.note = None;
        }
        if tab.note.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        let room = tab.block.room(&text);
        let mut recode = None;
        Panel::top("block-bar").frame(egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (start, len, file) = (tab.block.start, tab.block.len, tab.file_name.clone());
                ui.label(egui::RichText::new(tf!("A block of {file} at ${start:X}, {len} bytes")).strong());
                ui.label(
                    egui::RichText::new(counter_text(room))
                    .strong()
                    .color(if room == 0 { ui.visuals().warn_fg_color } else { theme::text() }),
                );
                ui.separator();
                ui.label(tr("Letters stored as"));
                if let Some(new) = coding_combo(ui, "block-bar-coding", &tab.block.rules.coding, &tab.suggested) {
                    recode = Some(new);
                }
                if tab.block.end != End::HighBit && tab.block.rules.coding.char_of(0).is_none() {
                    ui.label(tr("Fill with"));
                    ui.selectable_value(&mut tab.block.pad, Pad::Spaces, tr("spaces")).on_hover_text(tr("Text shorter than the room is filled out with spaces when it's written"));
                    ui.selectable_value(&mut tab.block.pad, Pad::Zeros, tr("zeros")).on_hover_text(tr("Text shorter than the room is filled out with zero bytes, up to the end marker"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Write into the file")).on_hover_text(tr("Ctrl+S")).clicked() {
                        act = Some(Act::Save);
                    }
                });
            });
            let end = tab.block.end.describe();
            let rules = if tab.block.rules.wraps() { tr("It has no line breaks, so Enter is for reading only: the text is written as one run.") } else { tr("Its line breaks are real and take room.") };
            ui.label(egui::RichText::new(format!("{end}. {rules} {}", tr("Nothing past the room given can be typed."))).color(theme::text_dim()));
            if let Some((note, _)) = &tab.note {
                ui.colored_label(ui.visuals().warn_fg_color, note);
            }
            if let Some((_, said)) = &tab.fix {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ui.visuals().warn_fg_color, said);
                    if ui.button(tr("Fix the checksum")).clicked() {
                        act = Some(Act::Fix);
                    }
                });
            }
        });
        if let Some(new) = recode {
            block_recode(&mut self.docs[index], new);
        }
        match act {
            Some(Act::Save) => {
                self.block_save(index);
            }
            Some(Act::Fix) => self.block_fix_checksum(index),
            None => {}
        }
    }
}

/// What the bar says about the room that's left.
pub(super) fn counter_text(room: usize) -> String {
    match room {
        0 => crate::i18n::tr("(No characters left)").to_string(),
        1 => crate::i18n::tr("(1 character left)").to_string(),
        n => crate::i18n::tf!("({n} characters left)"),
    }
}

enum Act {
    Save,
    Fix,
}

/// The ways to read the bytes as a box to choose from: the suggestions, then the own font orders and every set of
/// single bytes.
fn coding_combo(ui: &mut Ui, id: &str, current: &Coding, suggested: &[Coding]) -> Option<Coding> {
    use crate::i18n::tr;
    let mut chosen = None;
    egui::ComboBox::from_id_salt(id).selected_text(current.name()).width(260.0).show_ui(ui, |ui| {
        for coding in suggested {
            if ui.selectable_label(coding == current, coding.name()).clicked() {
                chosen = Some(*coding);
            }
        }
        ui.separator();
        ui.label(egui::RichText::new(tr("Own font orders")).color(theme::text_dim()));
        for delta in [65, 64, 32] {
            let coding = Coding::Offset(delta, None);
            if !suggested.contains(&coding) && ui.selectable_label(&coding == current, coding.name()).clicked() {
                chosen = Some(coding);
            }
        }
        ui.separator();
        ui.label(egui::RichText::new(tr("Character sets")).color(theme::text_dim()));
        for set in charset::all() {
            if matches!(set.family, charset::Family::Bytes) {
                let coding = Coding::Set { charset: set, state: 0 };
                if !suggested.contains(&coding) && ui.selectable_label(&coding == current, &set.name).clicked() {
                    chosen = Some(coding);
                }
            }
        }
    });
    chosen
}

/// Reads the text another way: the same bytes, new letters.
pub(super) fn block_recode(doc: &mut Document, coding: Coding) {
    let was_modified = doc.text.is_modified();
    let text = text_of(doc);
    let Some(tab) = doc.block.as_deref_mut() else { return };
    let Ok(shown) = tab.block.recode(&text, coding) else { return };
    let lines = lines_of(&shown);
    let last = doc.text.line_count().saturating_sub(1);
    doc.text.replace_lines(0, last, lines.clone());
    if !was_modified {
        doc.text.mark_saved();
    }
    tab.good = lines;
    tab.good_caret = 0;
    tab.seen = doc.text.version();
}

/// After an edit: what can't be written is taken out (or made the case the block keeps to), and an edit that would
/// take the text past the room is undone, each with a short note.
pub(super) fn enforce(doc: &mut Document) {
    let Some(tab) = doc.block.as_deref() else { return };
    if doc.text.version() == tab.seen {
        // Only the cursor moved: that's where a refused edit puts it back to.
        let at = (doc.text.caret_line, doc.text.caret_col);
        if at != tab.caret_seen {
            let lines: Vec<String> = doc.text.all_lines().iter().map(|l| l.to_string()).collect();
            let flat = flat_place(&lines, at.0, at.1);
            if let Some(tab) = doc.block.as_deref_mut() {
                tab.good_caret = flat;
                tab.caret_seen = at;
            }
        }
        return;
    }
    let lines: Vec<String> = doc.text.all_lines().iter().map(|l| l.to_string()).collect();
    let text = join(&lines);
    let caret = flat_place(&lines, doc.text.caret_line, doc.text.caret_col);
    let (tidy, new_caret, refused) = tab.block.rules.tidy(&text, caret);
    let used = tab.block.rules.used(&tidy);
    let room = tab.block.len;
    let last = doc.text.line_count().saturating_sub(1);
    let (shown, flat, note) = if used > room {
        // No room: it's refused whole, and the text is as it was.
        let good = join(&tab.good);
        (good, tab.good_caret, Some(crate::i18n::tf!("There's no room for that: it's {} too many for the space given.", used - room)))
    } else {
        let note = (!refused.is_empty()).then(|| {
            let which: String = refused.iter().take(5).collect();
            crate::i18n::tf!("Not written, because this block can't hold it: {which}")
        });
        (tidy, new_caret, note)
    };
    if shown != text {
        doc.text.replace_lines(0, last, lines_of(&shown));
        put_caret(doc, &shown, flat);
    }
    let version = doc.text.version();
    let Some(tab) = doc.block.as_deref_mut() else { return };
    tab.good = lines_of(&shown);
    tab.good_caret = flat;
    tab.seen = version;
    tab.caret_seen = (doc.text.caret_line, doc.text.caret_col);
    if let Some(note) = note {
        tab.say(note);
    }
}

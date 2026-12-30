//! The menu on a right click on an instrument in the tracker's sample list (both looks): the slot is chosen and its
//! actions are there to pick, each doing what the Disk op menu's item does, through the tracker's own `Act`s. Rename is
//! done in place in the list with the tab's naming (Enter keeps, Esc puts it back, one undo step).

use super::*;
use crate::i18n::tr;
use crate::tracker::doc::Target;

/// What the menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsItem {
    Play,
    Rename,
    SaveOne,
    SaveAll,
    Edit,
    Program,
    Replace,
    LoadFile,
    FromSynth,
    SaveWav,
    Clear,
}

impl InsItem {
    pub const ALL: [InsItem; 11] = [InsItem::Play, InsItem::Rename, InsItem::SaveOne, InsItem::SaveAll, InsItem::Edit, InsItem::Program, InsItem::Replace, InsItem::LoadFile, InsItem::FromSynth, InsItem::SaveWav, InsItem::Clear];

    pub fn label(self) -> String {
        match self {
            InsItem::Play => tr("Play"),
            InsItem::Rename => tr("Rename"),
            InsItem::SaveOne => tr("Save to the sample library\u{2026}"),
            InsItem::SaveAll => tr("Save all instruments to the library"),
            InsItem::Edit => tr("Edit in the sound editor"),
            InsItem::Program => tr("Program\u{2026}"),
            InsItem::Replace => tr("Replace from the library\u{2026}"),
            InsItem::LoadFile => tr("Load a sample from a file\u{2026}"),
            InsItem::FromSynth => tr("From the synthesizer\u{2026}"),
            InsItem::SaveWav => tr("Save as WAV\u{2026}"),
            InsItem::Clear => tr("Clear the sample"),
        }
        .to_string()
    }

    /// Whether it needs a sample in the slot (Rename, Save all, Replace and Load work on an empty one).
    pub fn needs_sample(self) -> bool {
        matches!(self, InsItem::Play | InsItem::SaveOne | InsItem::Edit | InsItem::Program | InsItem::SaveWav | InsItem::Clear)
    }
}

/// The label of the Save all button in the sample panel.
pub fn save_all_label() -> String {
    tr("SAVE ALL").to_string()
}

impl TrackerTab {
    /// An instrument dragged from the library and let go over a row of the sample list (`slot`, from 1, when the pointer
    /// is over one) is asked for in that slot. Anything let go elsewhere is left for the library's own box.
    pub(super) fn library_drop(&mut self, ctx: &egui::Context, response: &egui::Response, slot: Option<usize>) {
        let Some(n) = slot else { return };
        if !(response.contains_pointer() && ctx.input(|i| i.pointer.any_released()) && egui::DragAndDrop::has_payload_of_type::<std::path::PathBuf>(ctx)) {
            return;
        }
        if let Some(rel) = egui::DragAndDrop::take_payload::<std::path::PathBuf>(ctx)
            && rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            self.acts.push(Act::LibraryDrop(n, (*rel).clone()));
        }
    }

    /// Whether the slot has a sample in it.
    pub fn slot_has_sample(&self, n: usize) -> bool {
        self.editor.module.slot(n).is_some_and(|s| !s.data.is_empty())
    }

    /// The items of the slot's menu, each with whether it can be used.
    pub fn ins_menu_items(&self, n: usize) -> Vec<(InsItem, String, bool)> {
        let has = self.slot_has_sample(n);
        // Programs are only for the AAA Amiga's songs.
        let aaa = self.editor.module.aaa.is_some();
        InsItem::ALL.iter().filter(|&&i| aaa || i != InsItem::Program).map(|&i| (i, i.label(), has || !i.needs_sample())).collect()
    }

    /// The note that plays a slot at its own pitch: the middle key (ProTracker's C-2, FastTracker's C-4).
    pub fn ins_own_note(&self) -> u8 {
        let (lo, _) = self.editor.octave_range();
        let middle = if matches!(self.editor.module.target, Target::Amiga(_)) { 2 } else { 4 };
        (middle - lo) * 12 + 1
    }

    /// A right click on the instrument's row: it's chosen and the menu opens on it.
    pub(super) fn open_ins_menu(&mut self, n: usize) {
        self.naming = None;
        self.editor.select_sample(n as i32 - self.editor.sample as i32);
        self.ins_menu = Some(n);
    }

    /// An item picked, for the chosen slot.
    pub fn ins_choose(&mut self, item: InsItem) {
        let n = self.editor.sample;
        if item.needs_sample() && !self.slot_has_sample(n) {
            return;
        }
        match item {
            InsItem::Play => self.acts.push(Act::Audition(self.ins_own_note(), n)),
            InsItem::Rename => self.naming = Some((Naming::Sample, self.editor.module.slot_name(n))),
            InsItem::SaveOne => self.acts.push(Act::Sound(SoundCmd::TrackerToLibrary)),
            InsItem::SaveAll => self.acts.push(Act::Sound(SoundCmd::TrackerAllToLibrary)),
            InsItem::Edit => self.acts.push(Act::Sound(SoundCmd::TrackerEdit)),
            InsItem::Program => self.acts.push(Act::Program),
            InsItem::Replace => self.acts.push(Act::Sound(SoundCmd::TrackerFromLibrary)),
            InsItem::LoadFile => self.acts.push(Act::LoadSample),
            InsItem::FromSynth => self.acts.push(Act::FromSynth),
            InsItem::SaveWav => self.acts.push(Act::SaveSampleWav),
            InsItem::Clear => self.acts.push(Act::ClearSample),
        }
    }

    /// Shows the menu while it's open, on a right click on the list (`response` is the whole tab's).
    pub(super) fn ins_menu_ui(&mut self, response: &egui::Response) {
        let Some(n) = self.ins_menu else {
            if std::mem::take(&mut self.ins_shown) {
                egui::Popup::close_all(&response.ctx);
            }
            return;
        };
        let mut picked = None;
        let items = self.ins_menu_items(n);
        let shown = crate::fit::context_menu(response, |ui| {
            for (item, label, enabled) in &items {
                if ui.add_enabled(*enabled, egui::Button::new(label)).clicked() {
                    picked = Some(*item);
                }
            }
        })
        .is_some();
        self.ins_shown = shown;
        if !shown {
            self.ins_menu = None;
        }
        if let Some(item) = picked {
            self.ins_choose(item);
        }
    }
}

#[cfg(test)]
#[path = "tracker_insmenu_tests.rs"]
mod tests;

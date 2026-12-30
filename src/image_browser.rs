//! Browsing a disk, tape or CD image or an archive as a tab of its own. A folder opens in place, an image or
//! archive inside it opens a level further in, and a file opens as a read-only document of its own, named for where
//! it came from, so the previews, listings and encodings all work on it. Images of the kinds Limoniter can write
//! (see `image_edit`) can have files added, deleted and renamed too.

#[path = "image_edit.rs"]
mod image_edit;

use super::*;
use crate::legacy_docs::{self, Target};
use crate::media::{self, Entry, InfoSection, Volume};
pub(super) use image_edit::NewImageBox;
use image_edit::{Abilities, EditAction, Editing, Pending};

/// One image or archive being browsed, and the folder showing in it.
struct Level {
    name: String,
    volume: Box<dyn Volume>,
    folders: Vec<Entry>,
    entries: Vec<Entry>,
    /// What the image says about itself, read once, for File properties.
    info: Vec<InfoSection>,
    picture: Option<Vec<u8>>,
    /// What the disk's boot block is, if it has one, looked at once when the image is opened.
    boot: Option<crate::amiga_bootblock_id::Identity>,
}

pub(super) struct ImageBrowser {
    levels: Vec<Level>,
    selected: Option<usize>,
    /// Whether that was chosen, rather than being the first there is.
    picked: bool,
    problem: Option<String>,
    /// Whether the selected file is a document that can be converted or a picture that can be saved as PNG, kept
    /// for the place and entry it was found for.
    document: Option<(String, Option<legacy_docs::Kind>, Option<crate::pictures::Format>)>,
    /// Whether the selected file is crunched on the Amiga, and with what, kept for the place and entry it was found for.
    crunched: Option<(String, Option<crate::amiga_crunch::Found>)>,
    /// What a program chosen in the image says of itself (`file_kinds_exe`), kept for the place and entry it was read for.
    program: Option<(String, Vec<InfoSection>)>,
    /// The image's file, to change it.
    path: Option<PathBuf>,
    /// What can be changed, worked out when first drawn, or why nothing can (empty if it isn't a kind written).
    abilities: Option<Result<Abilities, String>>,
    pending: Vec<Pending>,
    editing: Option<Editing>,
    /// The image as it was before each change, to undo to.
    undo: Vec<Vec<u8>>,
    free: Option<u64>,
    /// Set when the image's file has been changed, for the tab to note its new time and size.
    changed: bool,
    /// The icons of the RISC OS applications in the folder showing, from each one's !Sprites, kept for the place
    /// they were read for.
    icons: Option<(String, Vec<Option<egui::TextureHandle>>)>,
    /// For a tape being loaded by a machine running beside it: where the tape has got to, set each frame.
    pub(super) tape_spot: Option<crate::zx_machine::TapeSpot>,
    /// For a flux image: the other reads of the same disk combined with it.
    combined: Vec<PathBuf>,
    /// For a damaged Amiga floppy: what a repaired copy would do, in a sentence or two, whether it's being asked about, and
    /// whether installing a standard bootable boot block is offered, and ticked.
    repair: Option<(String, bool, Option<bool>)>,
    /// The repair is of an HP 150 disk's first sector (see `media::hp150`), not of an Amiga's files.
    hp150: bool,
    /// Looking for a damaged file's replacement on other disks (0.26), under the repair.
    replace: Option<Box<crate::image_replace::ReplaceUi>>,
}

/// What a file holds: unpacked if it's packed with an Atari ST packer, decrunched if it's crunched data from the
/// Amiga, else as it is.
fn unpacked(bytes: &[u8]) -> Vec<u8> {
    let bytes = crate::st_packers::contents(bytes);
    crate::amiga_crunch::contents(&bytes).into_owned()
}

/// Files no larger than this are looked at, when selected, to see if they're documents to convert.
const MOST_DOCUMENT_BYTES: u64 = 4 * 1024 * 1024;

enum BrowserAction {
    Open(usize),
    Up,
    SaveCopy(usize),
    SavePng(usize),
    /// Opens a Spectrum tape's CODE block in the Character and sprite editor, at its address.
    OpenAsUdgs(usize),
    /// Saves what a crunched Amiga file decrunches to.
    SaveDecrunched(usize),
    ImageInHex,
    /// Shows or hides File properties, which says all the image says about itself.
    ToggleInfo,
    /// Converts a document: opened as text with None, or saved as Markdown, plain text or RTF.
    Convert(usize, Option<Target>),
    /// Changes the image.
    Edit(EditAction),
    /// Converts every document in this folder of the image to RTF, into a folder chosen.
    ConvertAllToRtf,
    /// Opens another read of the same disk, as flux, with this one: each sector from whichever read has it.
    Combine,
    /// Shows or hides what a repaired copy of a damaged disk would do.
    RepairAsk,
    /// Ticks or unticks installing a standard bootable boot block.
    RepairBoot,
    /// Saves the repaired copy and opens it.
    Repair,
    /// Saves the repaired copy with the damaged file made whole from the replacement chosen.
    RepairWithFile,
}

impl ImageBrowser {
    pub(super) fn new(name: String, volume: Box<dyn Volume>) -> Self {
        let mut browser = Self { levels: Vec::new(), selected: None, picked: false, problem: None, document: None, crunched: None, program: None, path: None, abilities: None, pending: Vec::new(), editing: None, undo: Vec::new(), free: None, changed: false, icons: None, tape_spot: None, combined: Vec::new(), repair: None, hp150: false, replace: None };
        browser.push(name, volume);
        browser
    }

    fn push(&mut self, name: String, volume: Box<dyn Volume>) {
        let mut rows = vec![("Format".to_string(), volume.describe())];
        rows.extend(volume.notes().into_iter().map(|note| (String::new(), note)));
        let mut info = vec![InfoSection { title: "Image".into(), rows }];
        info.extend(volume.info());
        let picture = volume.picture();
        let boot = volume.boot_block();
        self.levels.push(Level { name, volume, folders: Vec::new(), entries: Vec::new(), info, picture, boot });
        self.refresh();
    }

    /// Whether the image is a flux image, which another read of the same disk can be combined with.
    fn is_flux(&self) -> bool {
        self.path.as_deref().and_then(Path::extension).is_some_and(|e| matches!(e.to_string_lossy().to_ascii_lowercase().as_str(), "scp" | "hfe" | "raw"))
    }

    /// Combines another read of the same disk with this one's, and shows the disk made from them all.
    pub(super) fn combine_with(&mut self, other: PathBuf) -> Result<(), String> {
        let first = self.path.clone().ok_or_else(|| crate::i18n::tr("This image has no file to combine with.").to_string())?;
        let mut paths = vec![first];
        paths.extend(self.combined.iter().cloned());
        paths.push(other.clone());
        let volume = media::flux::open_combined(&paths)?;
        let name = self.levels[0].name.clone();
        self.levels.clear();
        self.combined.push(other);
        self.push(name, volume);
        Ok(())
    }

    /// What File properties shows of this tab.
    pub(super) fn view(&self) -> panels::ImageView<'_> {
        let level = self.level();
        let key = self.selected.map(|i| format!("{}#{i}", self.place()));
        let program: &[InfoSection] = match (&self.program, &key) {
            (Some((known, sections)), Some(key)) if known == key => sections,
            _ => &[],
        };
        panels::ImageView { place: self.place(), sections: &level.info, picture: level.picture.as_deref(), selected: self.selected.and_then(|i| level.entries.get(i)), program }
    }

    fn level(&self) -> &Level {
        self.levels.last().expect("a browser always has its image")
    }

    fn refresh(&mut self) {
        let level = self.levels.last_mut().expect("a browser always has its image");
        match level.volume.list(level.folders.last()) {
            Ok(entries) => {
                level.entries = entries;
                self.problem = None;
            }
            Err(problem) => {
                level.entries.clear();
                self.problem = Some(problem);
            }
        }
        self.selected = (!self.level().entries.is_empty()).then_some(0);
        self.picked = false;
    }

    /// Where the browser is, from the image's own name down: images, archives and folders.
    pub(super) fn place(&self) -> String {
        let mut parts = Vec::new();
        for level in &self.levels {
            parts.push(level.name.clone());
            parts.extend(level.folders.iter().map(|f| f.name.clone()));
        }
        parts.join(" \u{203A} ")
    }

    /// Reads the icons of the applications in the folder showing, once for each place.
    fn load_icons(&mut self, ctx: &Context) {
        let key = self.place();
        if self.icons.as_ref().is_some_and(|(known, icons)| *known == key && icons.len() == self.level().entries.len()) {
            return;
        }
        let level = self.level();
        let icons = level.entries.iter().map(|entry| application_icon(&*level.volume, entry)).enumerate();
        let icons = icons.map(|(i, icon)| icon.map(|p| ctx.load_texture(format!("riscos-icon-{i}"), egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba), egui::TextureOptions::LINEAR))).collect();
        self.icons = Some((key, icons));
    }

    /// Goes up a folder, or out of an image opened inside another. False at the top.
    fn up(&mut self) -> bool {
        let level = self.levels.last_mut().expect("a browser always has its image");
        if level.folders.pop().is_some() {
            self.refresh();
            return true;
        }
        if self.levels.len() > 1 {
            self.levels.pop();
            self.refresh();
            return true;
        }
        false
    }

    /// The document format of the file at this place, if it's one that can be converted, and its picture format, if
    /// it's a picture; read once when selected.
    fn document_kind(&mut self, index: usize) -> (Option<legacy_docs::Kind>, Option<crate::pictures::Format>) {
        let key = format!("{}#{index}", self.place());
        if let Some((known, kind, picture)) = &self.document
            && *known == key
        {
            return (*kind, *picture);
        }
        let Some(entry) = self.level().entries.get(index) else {
            return (None, None);
        };
        // Documents are small; pictures, such as a Photo CD's, can be larger.
        let (kind, picture) = if entry.is_dir || entry.size > crate::pictures::MOST_PICTURE_BYTES as u64 {
            (None, None)
        } else {
            self.take(index).ok().map(|(name, bytes)| (name, unpacked(&bytes))).map_or((None, None), |(name, bytes)| {
                let document = if bytes.len() as u64 <= MOST_DOCUMENT_BYTES { legacy_docs::detect(&name, &bytes) } else { None };
                (document, crate::pictures::detect(&name, &bytes))
            })
        };
        self.document = Some((key, kind, picture));
        (kind, picture)
    }

    /// Chooses an entry, as a click on it does.
    pub(super) fn select(&mut self, index: usize) {
        self.selected = Some(index);
        self.picked = true;
    }

    /// Whether the file at this place is crunched on the Amiga, and with what; read once when selected.
    fn crunch_kind(&mut self, index: usize) -> Option<crate::amiga_crunch::Found> {
        let key = format!("{}#{index}", self.place());
        if let Some((known, found)) = &self.crunched
            && *known == key
        {
            return found.clone();
        }
        let entry = self.level().entries.get(index)?;
        let found = if entry.is_dir || entry.size > crate::amiga_crunch::MOST as u64 { None } else { self.take(index).ok().and_then(|(_, bytes)| crate::amiga_crunch::recognise(&bytes)) };
        self.crunched = Some((key, found.clone()));
        found
    }

    /// What the program chosen says of itself (an Amiga, DOS or Windows executable), read once when selected. Files
    /// of 16 MB or more aren't read just to look.
    fn program_kind(&mut self, index: usize) {
        let key = format!("{}#{index}", self.place());
        if self.program.as_ref().is_some_and(|(known, _)| *known == key) {
            return;
        }
        let entry = self.level().entries.get(index);
        let sections = match entry {
            Some(entry) if !entry.is_dir && (2..16 << 20).contains(&entry.size) => self.take(index).ok().map(|(name, bytes)| crate::file_kinds_exe::sections_of(&bytes, &name)).unwrap_or_default(),
            _ => Vec::new(),
        };
        self.program = Some((key, sections));
    }

    /// A file's bytes and the name to open it under.
    fn take(&self, index: usize) -> Result<(String, Vec<u8>), String> {
        let level = self.level();
        let entry = level.entries.get(index).ok_or(crate::i18n::tr("Nothing is selected."))?;
        let bytes = level.volume.read(entry)?;
        Ok((entry.open_name.clone(), bytes))
    }

    /// A file's bytes, the name to save it under and its date. A RISC OS file's type goes on the end of its name, as
    /// its emulators and Limoniter itself read it back (`Prog,ffb`).
    fn take_to_save(&self, index: usize) -> Result<(String, Vec<u8>, Option<std::time::SystemTime>), String> {
        let (name, bytes) = self.take(index)?;
        Ok(match self.level().entries.get(index).and_then(|entry| entry.acorn.map(|acorn| (&entry.name, acorn))) {
            Some((own, acorn)) => (format!("{own}{}", acorn.suffix()), bytes, acorn.when()),
            None => (name, bytes, None),
        })
    }

    /// Whether a file was chosen by hand, not just the first in the list.
    pub(super) fn file_picked(&self) -> bool {
        self.picked && self.selected.and_then(|i| self.level().entries.get(i)).is_some_and(|entry| !entry.is_dir)
    }

    /// The file selected, taken out, if a file (not a folder) is selected.
    pub(super) fn selected_file(&self) -> Option<Result<(String, Vec<u8>), String>> {
        let index = self.selected?;
        let entry = self.level().entries.get(index)?;
        (!entry.is_dir).then(|| self.take(index))
    }

    /// Where a file loads, if the image says ("N bytes at ADDR").
    pub(super) fn load_address(&self, index: usize) -> Option<u16> {
        let detail = &self.level().entries.get(index)?.detail;
        detail.split(" at ").nth(1)?.trim().parse().ok()
    }

    /// The text preset the image has for a file in this folder, such as the Amiga's.
    fn text_preset(&self, index: usize) -> Option<&'static str> {
        let level = self.level();
        level.entries.get(index).and_then(|entry| level.volume.text_preset(entry))
    }

    /// Opens a folder in place, or an image inside this one. A file is handed back to open as a document.
    fn open(&mut self, index: usize) -> Option<Result<(String, Vec<u8>), String>> {
        let entry = self.level().entries.get(index)?.clone();
        if entry.is_dir {
            self.levels.last_mut().expect("a browser always has its image").folders.push(entry);
            self.refresh();
            return None;
        }
        // A file opened to read may be cut short of what's saved, as a CP/M text file is at its Ctrl+Z.
        let taken = self.take(index).map(|(name, bytes)| {
            let level = self.level();
            (name, level.volume.reading_bytes(&level.entries[index], bytes))
        });
        // A file packed with Pack-Ice or Atomik, or crunched data from the Amiga, opens as what it holds.
        let taken = taken.map(|(name, bytes)| (name, unpacked(&bytes)));
        if let Ok((name, bytes)) = &taken
            && media::is_nested_image(name, bytes)
            && let Ok(volume) = media::open(Arc::new(bytes.clone()), name)
        {
            self.push(name.clone(), volume);
            return None;
        }
        Some(taken)
    }

    fn draw(&mut self, ui: &mut Ui, info_open: bool) -> Option<BrowserAction> {
        let mut action = None;
        let (document, picture) = self.selected.map_or((None, None), |i| self.document_kind(i));
        let crunched = self.selected.and_then(|i| self.crunch_kind(i));
        if let Some(i) = self.selected {
            self.program_kind(i);
        }
        let level = self.levels.last().expect("a browser always has its image");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(self.place()).strong().size(14.0));
        });
        ui.label(RichText::new(level.volume.describe()).color(theme::text_dim()));
        if let Some(notes) = self.path.as_deref().and_then(crate::disk_notes::read) {
            ui.label(RichText::new(crate::i18n::tr("\u{1F4DD} Notes")).color(theme::text_faint()).size(11.5)).on_hover_text(notes);
        }
        for note in level.volume.notes() {
            ui.label(RichText::new(note).color(theme::text_faint()).size(11.5));
        }
        if let Some(boot) = &level.boot {
            // A virus is in the warning colour; anything else is only said, quietly.
            let colour = if boot.is_virus() { theme::problem_mark() } else { theme::text_faint() };
            ui.add(egui::Label::new(RichText::new(boot.line()).color(colour).size(11.5)).wrap()).on_hover_text(crate::i18n::tf!("Recognised by: {}", boot.source));
        }
        if let Some((preview, asking, boot)) = self.repair.as_ref().filter(|_| self.levels.len() == 1) {
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(*asking, crate::i18n::tr("Repair a copy\u{2026}")).on_hover_text(if self.hp150 { crate::i18n::tr("Make a copy of this disk with its first sector made again, so an HP 150 and other programs can read it. This image isn't changed.") } else { crate::i18n::tr("Make a copy of this disk with the damaged files taken off and the bad blocks replaced by clean formatted ones, so the missing files can be put back from another source. This image isn't changed.") }).clicked() {
                    action = Some(BrowserAction::RepairAsk);
                }
            });
            if *asking {
                ui.label(RichText::new(preview).size(12.0));
                if let Some(ticked) = boot {
                    let mut ticked = *ticked;
                    if ui.checkbox(&mut ticked, crate::i18n::tr("Install a standard bootable boot block")).on_hover_text(crate::i18n::tr("Replaces the disk's boot block with the standard one that starts AmigaDOS. Ticked when the boot block is damaged; left unticked when it reads but isn't the standard one, as old disks often carried boot-block viruses.")).clicked() {
                        action = Some(BrowserAction::RepairBoot);
                    }
                }
                if let Some(replace) = self.replace.as_mut()
                    && let Some(image) = self.path.as_deref()
                    && replace.draw(ui, image)
                {
                    action = Some(BrowserAction::RepairWithFile);
                }
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Save the repaired copy")).on_hover_text(if self.hp150 { crate::i18n::tr("Saved beside this image as NAME (repaired).img") } else { crate::i18n::tr("Saved beside this image as NAME (repaired).adf, with NAME (repaired).txt listing the files to replace") }).clicked() {
                        action = Some(BrowserAction::Repair);
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        action = Some(BrowserAction::RepairAsk);
                    }
                });
            }
        }
        if let Some(problem) = &self.problem {
            ui.label(RichText::new(problem).color(theme::rainbow_mistake()));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let at_top = self.levels.len() == 1 && level.folders.is_empty();
            if ui.add_enabled(!at_top, Button::new(crate::i18n::tr("\u{2191} Up"))).on_hover_text(crate::i18n::tr("Up a folder (Backspace)")).clicked() {
                action = Some(BrowserAction::Up);
            }
            let chosen = self.selected.filter(|i| *i < level.entries.len());
            if ui.add_enabled(chosen.is_some(), Button::new(crate::i18n::tr("Open"))).on_hover_text(crate::i18n::tr("Open the file, folder or image inside (Enter, or double-click)")).clicked() {
                action = chosen.map(BrowserAction::Open);
            }
            let is_file = chosen.is_some_and(|i| !level.entries[i].is_dir);
            if ui.add_enabled(is_file, Button::new(crate::i18n::tr("Save a copy\u{2026}"))).on_hover_text(crate::i18n::tr("Write the file out of the image, exactly as it is")).clicked() {
                action = chosen.map(BrowserAction::SaveCopy);
            }
            if let (Some(i), Some(format)) = (chosen, picture)
                && ui.button(crate::i18n::tr("Save as PNG\u{2026}")).on_hover_text(crate::i18n::tf!("Save this {} as a PNG, pixel for pixel", format.name())).clicked()
            {
                action = Some(BrowserAction::SavePng(i));
            }
            if let Some(i) = chosen
                && let Some(entry) = level.entries.get(i).filter(|e| !e.is_dir && e.kind == "Code" && e.size > 0 && e.size.is_multiple_of(8) && e.size <= 65536)
                && self.load_address(i).is_some()
            {
                let sets = entry.size.is_multiple_of(crate::zx_udg::SET_BYTES as u64);
                let label = if sets { crate::i18n::tr("Open as characters\u{2026}") } else { crate::i18n::tr("Open as UDGs\u{2026}") };
                if ui.button(label).on_hover_text(crate::i18n::tr("Open this CODE block in the Character and sprite editor, 8 bytes a character, keeping the address it loads at")).clicked() {
                    action = Some(BrowserAction::OpenAsUdgs(i));
                }
            }
            if let (Some(i), Some(found)) = (chosen, &crunched) {
                let label = if found.program { crate::i18n::tr("Save the decrunched program\u{2026}") } else { crate::i18n::tr("Save the decrunched file\u{2026}") };
                if ui.button(label).on_hover_text(crate::amiga_crunch::said(found)).clicked() {
                    action = Some(BrowserAction::SaveDecrunched(i));
                }
            }
            if let (Some(i), Some(kind)) = (chosen, document) {
                crate::fit::menu_button(ui, crate::i18n::tf!("Convert ({})", kind.name()), |ui| {
                    if ui.button(crate::i18n::tr("Open as text")).on_hover_text(crate::i18n::tr("The document's text in a new tab, its formatting codes taken out")).clicked() {
                        action = Some(BrowserAction::Convert(i, None));
                        ui.close();
                    }
                    for (label, target) in [("Save as Markdown\u{2026}", Target::Markdown), ("Save as plain text\u{2026}", Target::Text), ("Save as RTF\u{2026}", Target::Rtf), ("Save as CSV\u{2026}", Target::Csv)] {
                        if ui.button(crate::i18n::tr(label)).clicked() {
                            action = Some(BrowserAction::Convert(i, Some(target)));
                            ui.close();
                        }
                    }
                });
            }
            if ui.button(crate::i18n::tr("All documents to RTF\u{2026}")).on_hover_text(crate::i18n::tr("Convert every old word processor's document in this folder to RTF, into a folder you choose, and report what each one lost")).clicked() {
                action = Some(BrowserAction::ConvertAllToRtf);
            }
            if self.levels.len() == 1
                && self.is_flux()
                && ui.button(crate::i18n::tr("Combine with another read\u{2026}")).on_hover_text(crate::i18n::tr("Open another flux read of the same disk with this one: each sector is taken from whichever read has it, and sectors neither has right are got back from both together")).clicked()
            {
                action = Some(BrowserAction::Combine);
            }
            if self.levels.len() == 1 && ui.button(crate::i18n::tr("Show the image in hex")).on_hover_text(crate::i18n::tr("Open the image file itself, read only, as bytes")).clicked() {
                action = Some(BrowserAction::ImageInHex);
            }
            if ui.selectable_label(info_open, crate::i18n::tr("\u{2139} Info")).on_hover_text(crate::i18n::tr("Show everything the image says about itself, and about the chosen file, in File properties")).clicked() {
                action = Some(BrowserAction::ToggleInfo);
            }
        });
        if let Some(found) = &crunched {
            let what = if found.program { crate::i18n::tf!("{}: opened, it shows as it is; Disassemble shows it decrunched.", crate::amiga_crunch::said(found)) } else { crate::i18n::tf!("{}: opened, it shows as what it holds.", crate::amiga_crunch::said(found)) };
            ui.label(RichText::new(what).color(theme::text_faint()).size(11.5));
        }
        let chosen = self.selected.filter(|i| *i < self.level().entries.len());
        let mut edit = None;
        ui.horizontal_wrapped(|ui| self.edit_buttons(ui, chosen, &mut edit));
        if self.levels.len() == 1
            && let Some(why) = self.not_writable().filter(|w| !w.is_empty())
        {
            ui.label(RichText::new(crate::i18n::tf!("Read only: {why}")).color(theme::text_faint()).size(11.5));
        } else if let Some(free) = self.free.or_else(|| self.abilities().and_then(|a| a.free)) {
            ui.label(RichText::new(crate::i18n::tf!("{} free", short_size(free))).color(theme::text_faint()).size(11.5));
        }
        self.edit_panels(ui, &mut edit);
        if let Some(edit) = edit {
            action = Some(BrowserAction::Edit(edit));
        }
        ui.separator();
        self.load_icons(ui.ctx());
        let icons = self.icons.as_ref().map(|(_, icons)| icons.as_slice()).unwrap_or_default();
        let entries = &self.levels.last().expect("a browser always has its image").entries;
        let (volume, spot) = (&self.levels.last().expect("a browser always has its image").volume, self.tape_spot.as_ref());
        if entries.is_empty() && self.problem.is_none() {
            ui.label(RichText::new(crate::i18n::tr("This folder is empty.")).color(theme::text_faint()));
        }
        egui::ScrollArea::vertical().id_salt("image-browser").auto_shrink([false, false]).show(ui, |ui| {
            // While its tape runs in the built-in Spectrum, a last column shows how much of each file is loaded.
            egui::Grid::new("image-browser-grid").num_columns(if spot.is_some() { 5 } else { 4 }).spacing([18.0, 3.0]).striped(true).show(ui, |ui| {
                for header in ["Name", "Type", "Size", "Details"] {
                    ui.label(RichText::new(header).color(theme::text_dim()).size(12.0));
                }
                if spot.is_some() {
                    ui.label(RichText::new(crate::i18n::tr("Loaded")).color(theme::text_dim()).size(12.0));
                }
                ui.end_row();
                for (index, entry) in entries.iter().enumerate() {
                    let own_icon = icons.get(index).and_then(Option::as_ref);
                    let icon = if own_icon.is_some() { "" } else if entry.is_dir { "\u{1F4C1} " } else { "" };
                    // Where a machine loading this tape has got to: the file being loaded, and the ones before it.
                    let progress = spot.and_then(|spot| volume.tape_blocks(entry).map(|blocks| (spot, blocks)));
                    let (loading_now, loaded) = progress.map_or((false, false), |(spot, (first, last))| (spot.block >= first && spot.block <= last, spot.block > last));
                    let backdrop = ui.painter().add(egui::Shape::Noop);
                    // A file or folder that sectors which couldn't be read have damaged is marked, and says why.
                    let damaged = volume.damage(entry);
                    let name = format!("{}{icon}{}", if damaged.is_some() { "\u{26A0} " } else { "" }, entry.name);
                    let name = if damaged.is_some() {
                        RichText::new(name).color(theme::rainbow_mistake())
                    } else if loading_now { RichText::new(format!("\u{25B6} {name}")).strong() } else if loaded { RichText::new(name).color(theme::text_faint()) } else { RichText::new(name) };
                    let row = match own_icon {
                        Some(texture) => {
                            let picture = egui::Image::from_texture(texture).fit_to_exact_size(texture.size_vec2() * (18.0 / texture.size_vec2().y).min(36.0 / texture.size_vec2().x));
                            ui.add(egui::Button::selectable(self.selected == Some(index), (picture, name)))
                        }
                        None => ui.add(egui::Button::selectable(self.selected == Some(index), name)),
                    };
                    let row = match &damaged {
                        Some(why) => row.on_hover_text(why),
                        None => row,
                    };
                    // Read out as an option in the list, with its type, size and details; reached with Tab, it's
                    // chosen, and Enter opens it.
                    let size = if entry.is_dir { String::new() } else { short_size(entry.size) };
                    let what = [entry.kind.as_str(), size.as_str(), entry.detail.as_str(), damaged.as_deref().unwrap_or("")].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
                    crate::access::chosen(&row, egui::Role::ListBoxOption, self.selected == Some(index), &entry.name);
                    // Machines panel (machpanel26): while it's open, a file can be dragged out onto a machine.
                    if !entry.is_dir {
                        crate::machines_panel::drag_source(ui, &row, || volume.read(entry).ok().map(|bytes| crate::machines_panel::Carried::from_image(&entry.name, bytes)));
                    }
                    crate::access::describe(&row, &what);
                    if row.gained_focus() {
                        self.selected = Some(index);
                        // The first can be given the keyboard with nobody having chosen it.
                        self.picked |= index > 0;
                    }
                    if row.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        action = Some(BrowserAction::Open(index));
                    } else if row.clicked() {
                        self.selected = Some(index);
                        self.picked = true;
                    }
                    if row.double_clicked() {
                        action = Some(BrowserAction::Open(index));
                    }
                    ui.label(&entry.kind);
                    ui.label(if entry.is_dir { String::new() } else { short_size(entry.size) });
                    let mut last = ui.label(RichText::new(&entry.detail).color(theme::text_dim()));
                    if let Some(spot) = spot {
                        last = match volume.tape_blocks(entry) {
                            Some((first, end)) => tape_bar(ui, spot.file_progress(first, end)),
                            None => ui.label(""),
                        };
                    }
                    if loading_now {
                        // Strong while the tape is going, and quieter once it has stopped or ended.
                        let strength = if spot.is_some_and(|spot| spot.loading) { 0.27 } else { 0.11 };
                        let wide = egui::Rect::from_min_max(row.rect.min, egui::pos2(last.rect.max.x.max(row.rect.max.x), row.rect.max.y)).expand2(egui::vec2(6.0, 1.0));
                        ui.painter().set(backdrop, egui::Shape::rect_filled(wide, 3.0, theme::accent().gamma_multiply(strength)));
                    }
                    ui.end_row();
                }
            });
        });
        // The keyboard moves through the list when nothing else wants it.
        if ui.ctx().memory(|m| m.focused().is_none()) && self.editing.is_none() {
            let count = entries.len();
            let writable = self.levels.len() == 1 && matches!(self.abilities, Some(Ok(_)));
            ui.ctx().input(|input| {
                if input.key_pressed(Key::ArrowDown) && count > 0 {
                    self.selected = Some(self.selected.map_or(0, |i| (i + 1).min(count - 1)));
                    self.picked = true;
                }
                if input.key_pressed(Key::ArrowUp) && count > 0 {
                    self.selected = Some(self.selected.map_or(0, |i| i.saturating_sub(1)));
                    self.picked = true;
                }
                if input.key_pressed(Key::Enter) {
                    action = self.selected.map(BrowserAction::Open);
                }
                if input.key_pressed(Key::Backspace) {
                    action = Some(BrowserAction::Up);
                }
                if writable && input.key_pressed(Key::F2) {
                    action = self.selected.map(|i| BrowserAction::Edit(EditAction::StartRename(i)));
                }
                if writable && input.key_pressed(Key::Delete) {
                    action = self.selected.map(|i| BrowserAction::Edit(EditAction::StartDelete(i)));
                }
            });
        }
        action
    }
}

/// A RISC OS application's icon, as the desktop shows it: the sprite in its !Sprites with the application's own name.
/// The small one is `sm!name`.
fn application_icon(volume: &dyn Volume, entry: &Entry) -> Option<crate::pictures::Picture> {
    if !entry.is_dir || entry.kind != media::riscos::APPLICATION {
        return None;
    }
    let sprites = volume.list(Some(entry)).ok()?.into_iter().find(|e| !e.is_dir && e.name.eq_ignore_ascii_case("!Sprites") && e.size <= 256 * 1024)?;
    let bytes = volume.read(&sprites).ok()?;
    crate::pictures::riscos::named(&bytes, &entry.name).or_else(|| crate::pictures::riscos::named(&bytes, &format!("sm{}", entry.name)))
}

/// A file's loading progress, from 0 to 1, as a small bar in its row of a tape's list.
fn tape_bar(ui: &mut Ui, progress: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(64.0, 7.0), egui::Sense::hover());
    let rect = rect.translate(egui::vec2(0.0, 1.0));
    ui.painter().rect_filled(rect, 2.0, theme::text_faint().gamma_multiply(0.3));
    if progress > 0.0 {
        let filled = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * progress.clamp(0.0, 1.0), rect.height()));
        ui.painter().rect_filled(filled, 2.0, theme::accent());
    }
    let percent = (progress * 100.0).round() as u32;
    let words = crate::i18n::tf!("{percent}% loaded");
    crate::access::named(&response, egui::Role::ProgressIndicator, &words);
    response.on_hover_text(words)
}

/// Gives a file saved out of an image the date it had there, where the disk takes it.
fn keep_date(path: &Path, when: Option<std::time::SystemTime>) {
    if let Some(when) = when
        && let Ok(file) = std::fs::File::options().write(true).open(path)
    {
        file.set_modified(when).ok();
    }
}

/// A read-only tab browsing the image at this path. Its size and time are noted, so it isn't taken for changed
/// by another program the next time the window comes back into focus.
pub(super) fn image_document(path: &Path) -> Result<Document, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let volume = media::open_file(path)?;
    let mut doc = Document::new(String::new());
    doc.path = Some(path.to_path_buf());
    doc.set_read_only(true);
    doc.disk_stamp = file_stamp(path);
    let mut browser = ImageBrowser::new(name, volume);
    browser.path = Some(path.to_path_buf());
    let planned = media::write::amiga_repair::plan(path);
    browser.replace = planned.as_ref().and_then(|r| crate::image_replace::ReplaceUi::new(r.removed.iter().filter_map(|f| f.size.map(|s| (f.path.clone(), s))).collect(), path)).map(Box::new);
    browser.repair = planned.map(|r| (r.preview(), false, r.boot_offer));
    if let Some(files) = media::hp150::plan(path) {
        browser.hp150 = true;
        browser.repair = Some((crate::i18n::tf!("This HP 150 disk's first sector, which says how the disk is laid out, is damaged. Everything else is whole ({files} files), so it's shown here as if the sector were good. The copy gets the sector every HP 150 disk has."), false, None));
    }
    doc.browser = Some(Box::new(browser));
    Ok(doc)
}

impl Limoniter {
    /// After a browser has changed its image, the tab notes the file's new size and time, so it isn't taken for
    /// changed by another program.
    pub(super) fn note_image_changed(&mut self, index: usize) {
        let doc = &mut self.docs[index];
        if let Some(browser) = doc.browser.as_mut()
            && std::mem::take(&mut browser.changed)
            && let Some(path) = &doc.path
        {
            doc.disk_stamp = file_stamp(path);
        }
    }

    /// Files dropped on a browser tab whose image can be changed go onto the image. True if they were taken.
    pub(super) fn drop_on_image(&mut self, paths: &[PathBuf]) -> bool {
        let index = self.active;
        let Some(browser) = self.docs[index].browser.as_mut() else {
            return false;
        };
        if paths.is_empty() || browser.abilities().is_none() {
            return false;
        }
        browser.act(EditAction::AddPaths(paths.to_vec()));
        true
    }

    /// Opens an image or archive in a browser tab. False if it isn't one this can read, to be opened as a file.
    pub(super) fn open_image(&mut self, path: &Path) -> bool {
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        let len = file.metadata().map_or(0, |m| m.len());
        let mut head = vec![0u8; len.min(0x8800) as usize];
        if std::io::Read::read_exact(&mut file, &mut head).is_err() {
            return false;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !media::is_image(&name, &head, len) {
            return false;
        }
        let doc = match image_document(path) {
            Ok(doc) => doc,
            Err(problem) => {
                self.message("Open an image", crate::i18n::tf!("{name} couldn't be read as an image, so it opens as a file instead.\n\n{problem}"));
                return false;
            }
        };
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.note_recent_file(path);
        true
    }

    /// Opens a file from the image a browser shows, in a tab of its own. A BASIC program from a Spectrum tape or
    /// snapshot brings the UDGs the tape loads or the snapshot has, for its listing to draw.
    pub(super) fn open_from_browser(&mut self, index: usize, i: usize) {
        let Some(browser) = self.docs[index].browser.as_mut() else {
            return;
        };
        let load_address = browser.load_address(i);
        match browser.open(i) {
            None => {}
            Some(Ok((name, bytes))) => {
                let place = browser.place();
                // A spreadsheet opens in the data viewer, as one on disk does. One that can't be read opens as its bytes.
                if let Some(sheets) = data_view_host::sheets_inside(&name, &bytes) {
                    self.open_data_sheets(&format!("{place} \u{203A} {name}"), sheets, None);
                    return;
                }
                let mut doc = Document::from_image_file(format!("{place} \u{203A} {name}"), bytes, browser.text_preset(i));
                doc.preview_view = self.opening_view(Some(Path::new(&name)), doc.picture.is_some() || matches!(Self::preview_kind(&doc), Some(preview::Kind::Module | preview::Kind::Sound)) || Self::amos_or_stos(&doc));
                doc.load_address = load_address;
                let image = self.docs[index].path.clone();
                let ending = image.as_deref().and_then(Path::extension).and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
                let program = Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case("bas"));
                doc.from_tape = matches!(ending.as_str(), "tap" | "tzx");
                if program
                    && matches!(ending.as_str(), "tap" | "tzx" | "sna" | "z80")
                    && let Some(udgs) = image.and_then(|path| std::fs::read(path).ok()).and_then(|image| zx_host::udgs_in_file(&image, &ending))
                {
                    let from = if matches!(ending.as_str(), "tap" | "tzx") { "the tape it came from" } else { "the snapshot it came from" };
                    doc.text.zx = Some(Box::new(crate::zx_graphics::ZxText { udgs, udgs_from: Some(from.into()), ..Default::default() }));
                }
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
            }
            Some(Err(problem)) => self.message("Open from an image", problem),
        }
    }

    /// Draws the browser in the text's place, and does what's asked of it.
    /// Where the built-in machine running the tape of the tab with this id has got to, if there's one. A session
    /// belongs to the tab it was started from, so another tab of a tape with the same name shows nothing.
    pub(super) fn tape_spot_of(&self, doc_id: u64) -> Option<crate::zx_machine::TapeSpot> {
        self.running.sessions.iter().find_map(|s| match &s.kind {
            run_host::SessionKind::BuiltIn { machine, doc_id: d, run, .. } if *d == doc_id && matches!(run.format, crate::running::Format::Tap | crate::running::Format::Tzx) => machine.tape_spot(),
            _ => None,
        })
    }

    /// Saves the repaired copy of the image in this tab, beside it with its report, and opens the copy.
    pub(super) fn repair_open_image(&mut self, index: usize) {
        let Some(path) = self.docs[index].path.clone() else {
            return;
        };
        if self.docs[index].browser.as_ref().is_some_and(|b| b.hp150) {
            match media::hp150::save(&path) {
                Ok(copy) => {
                    self.open_path(&copy);
                    self.message("Repair a copy", crate::i18n::tf!("Saved the repaired copy as {}.", copy.display()));
                }
                Err(problem) => self.message("Repair a copy", problem),
            }
            return;
        }
        let boot = self.docs[index].browser.as_ref().and_then(|b| b.repair.as_ref()).and_then(|r| r.2);
        match media::write::amiga_repair::save(&path, boot) {
            Ok((copy, report, repaired)) => {
                if let Some(browser) = self.docs[index].browser.as_mut() {
                    browser.repair = browser.repair.take().map(|(preview, _, boot)| (preview, false, boot));
                }
                self.open_path(&copy);
                self.message("Repair a copy", crate::i18n::tf!("Saved the repaired copy as {} and its report as {}.\n\n{}\n\nFiles can be added to the copy here to put back what was removed.", copy.display(), report.display(), repaired.preview()));
            }
            Err(problem) => self.message("Repair a copy", problem),
        }
    }

    /// As `repair_open_image`, with the damaged file made whole from the replacement chosen.
    pub(super) fn repair_open_image_with_file(&mut self, index: usize) {
        let Some(path) = self.docs[index].path.clone() else {
            return;
        };
        let Some((file, bytes, from)) = self.docs[index].browser.as_mut().and_then(|b| b.replace.as_mut()).and_then(|r| r.chosen.take()) else {
            return;
        };
        let boot = self.docs[index].browser.as_ref().and_then(|b| b.repair.as_ref()).and_then(|r| r.2);
        match media::write::amiga_replace::save_with_file(&path, &file, &bytes, &from, boot) {
            Ok((copy, report, repaired)) => {
                self.open_path(&copy);
                self.message("Repair a copy", crate::i18n::tf!("Saved the repaired copy as {} and its report as {}.\n\n{}", copy.display(), report.display(), repaired.preview()));
            }
            Err(problem) => self.message("Repair a copy", problem),
        }
    }

    pub(super) fn browser_view(&mut self, ui: &mut Ui) {
        let index = self.active;
        let info_open = self.panels.file_properties;
        if self.docs[index].browser.is_none() {
            return;
        }
        // A catalogue that knows this tape, disk or snapshot says so, above it.
        self.catalogue_note(ui, index);
        // A machine running this tape, started from this tab, says which of its files it's loading.
        let spot = self.tape_spot_of(self.docs[index].id);
        let Some(browser) = self.docs[index].browser.as_mut() else {
            return;
        };
        browser.tape_spot = spot;
        let action = egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| browser.draw(ui, info_open)).inner;
        match action {
            Some(BrowserAction::Up) => {
                browser.up();
            }
            Some(BrowserAction::Open(i)) => self.open_from_browser(index, i),
            Some(BrowserAction::Combine) => {
                let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Another read of the same disk")).add_filter(crate::i18n::tr("Flux image"), &["scp", "hfe", "raw"]);
                if let Some(folder) = self.docs[index].path.as_deref().and_then(Path::parent) {
                    picker = picker.set_directory(folder);
                }
                if let Some(other) = picker.pick_file()
                    && let Some(browser) = self.docs[index].browser.as_mut()
                    && let Err(problem) = browser.combine_with(other)
                {
                    self.message("Combine with another read", problem);
                }
            }
            Some(BrowserAction::SaveCopy(i)) => match browser.take_to_save(i) {
                Ok((name, bytes, when)) => {
                    let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save a copy of the file")).set_file_name(&name);
                    if let Some(folder) = self.docs[index].path.as_deref().and_then(Path::parent) {
                        picker = picker.set_directory(folder);
                    }
                    if let Some(target) = picker.save_file() {
                        match codec::write_file(&target, &bytes) {
                            Ok(()) => keep_date(&target, when),
                            Err(e) => self.message("Save a copy", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display())),
                        }
                    }
                }
                Err(problem) => self.message("Save a copy", problem),
            },
            Some(BrowserAction::SaveDecrunched(i)) => match browser.take(i) {
                Ok((name, bytes)) => match crate::amiga_crunch::decrunch(&bytes) {
                    Some(Ok(decrunched)) => {
                        let title = if decrunched.found.program { "Save the decrunched program" } else { "Save the decrunched file" };
                        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr(title)).set_file_name(&name);
                        if let Some(folder) = self.docs[index].path.as_deref().and_then(Path::parent) {
                            picker = picker.set_directory(folder);
                        }
                        if let Some(target) = picker.save_file()
                            && let Err(e) = codec::write_file(&target, &decrunched.bytes)
                        {
                            self.message(title, crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
                        }
                    }
                    Some(Err(why)) => self.message("Save the decrunched program", why),
                    None => {}
                },
                Err(problem) => self.message("Save the decrunched program", problem),
            },
            Some(BrowserAction::OpenAsUdgs(i)) => {
                let address = browser.load_address(i);
                match browser.take(i) {
                    Ok((name, bytes)) => {
                        self.open_zx_code(&name, address.unwrap_or(crate::zx_udg::UDG_ADDRESS), &bytes);
                    }
                    Err(problem) => self.message("Open as UDGs", problem),
                }
            }
            Some(BrowserAction::SavePng(i)) => {
                let png = browser.take(i).and_then(|(name, bytes)| {
                    let bytes = unpacked(&bytes);
                    let format = crate::pictures::detect(&name, &bytes).ok_or(crate::i18n::tr("This isn't a picture Limoniter can read."))?;
                    let png = crate::pictures::to_png(&crate::pictures::decode_named(format, &name, &bytes)?)?;
                    Ok((name, png))
                });
                match png {
                    Ok((name, png)) => {
                        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the picture as PNG")).set_file_name(crate::pictures::png_name(&name)).add_filter(crate::i18n::tr("PNG picture"), &["png"]);
                        if let Some(folder) = self.docs[index].path.as_deref().and_then(Path::parent) {
                            picker = picker.set_directory(folder);
                        }
                        if let Some(target) = picker.save_file()
                            && let Err(e) = codec::write_file(&target, &png)
                        {
                            self.message("Save as PNG", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
                        }
                    }
                    Err(problem) => self.message("Save as PNG", problem),
                }
            }
            Some(BrowserAction::Convert(i, target)) => {
                let converted = browser.take(i).and_then(|(name, bytes)| {
                    let bytes = unpacked(&bytes);
                    let kind = legacy_docs::detect(&name, &bytes).ok_or(crate::i18n::tr("This isn't a document Limoniter can convert."))?;
                    Ok((name, legacy_docs::convert(kind, &bytes)?))
                });
                let (name, doc) = match converted {
                    Ok(done) => done,
                    Err(problem) => return self.message("Convert a document", problem),
                };
                let stem = Path::new(&name).file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned());
                let lost = if doc.notes.is_empty() { String::new() } else { format!("\n\n{}", doc.notes.join("\n")) };
                match target {
                    None => {
                        let place = browser.place();
                        let mut opened = Document::from_image_file(format!("{place} \u{203A} {stem} (as text).txt"), Target::Text.write(&doc).into_bytes(), None);
                        opened.preview_view = self.opening_view(Some(Path::new("x.txt")), false);
                        self.docs.push(opened);
                        self.active = self.docs.len() - 1;
                    }
                    Some(target) => {
                        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tf!("Save as {}", match target {
                            Target::Markdown => "Markdown",
                            Target::Text => "plain text",
                            Target::Rtf => "RTF",
            Target::Csv => "CSV",
                        })).set_file_name(format!("{stem}.{}", target.ending()));
                        if let Some(folder) = self.docs[index].path.as_deref().and_then(Path::parent) {
                            picker = picker.set_directory(folder);
                        }
                        if let Some(path) = picker.save_file() {
                            match codec::write_file(&path, target.write(&doc).as_bytes()) {
                                Ok(()) if !lost.is_empty() => self.message("Convert a document", crate::i18n::tf!("Saved {}, from {}.{lost}", path.display(), doc.format)),
                                Ok(()) => {}
                                Err(e) => self.message("Convert a document", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display())),
                            }
                        }
                    }
                }
            }
            Some(BrowserAction::ConvertAllToRtf) => {
                // Every file here that a reader recognises, taken out of the image (and unpacked, if it's crunched).
                let mut files = Vec::new();
                for i in 0..browser.level().entries.len() {
                    if browser.level().entries[i].is_dir || browser.level().entries[i].size > MOST_DOCUMENT_BYTES {
                        continue;
                    }
                    match browser.take(i) {
                        Ok((name, bytes)) => {
                            let bytes = unpacked(&bytes);
                            if legacy_docs::detect(&name, &bytes).is_some() {
                                files.push((name, Ok(bytes)));
                            }
                        }
                        Err(why) => files.push((browser.level().entries[i].open_name.clone(), Err(why))),
                    }
                }
                let start = self.docs[index].path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
                self.convert_documents_to_rtf(files, start);
            }
            Some(BrowserAction::RepairAsk) => {
                if let Some((_, asking, _)) = &mut browser.repair {
                    *asking = !*asking;
                }
            }
            Some(BrowserAction::RepairBoot) => {
                if let Some((_, _, Some(ticked))) = &mut browser.repair {
                    *ticked = !*ticked;
                }
            }
            Some(BrowserAction::Repair) => self.repair_open_image(index),
            Some(BrowserAction::RepairWithFile) => self.repair_open_image_with_file(index),
            Some(BrowserAction::ToggleInfo) => {
                self.panels.file_properties = !info_open;
            }
            Some(BrowserAction::Edit(edit)) => {
                browser.act(edit);
                self.note_image_changed(index);
            }
            Some(BrowserAction::ImageInHex) => {
                let Some(path) = self.docs[index].path.clone() else {
                    return;
                };
                match std::fs::metadata(&path) {
                    Ok(meta) if meta.len() <= codec::MAX_FILE_BYTES => match std::fs::read(&path) {
                        Ok(bytes) => {
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let mut doc = Document::from_image_file(format!("{name} (bytes)"), Vec::new(), None);
                            doc.hex.load(bytes);
                            doc.hex_mode = true;
                            self.docs.push(doc);
                            self.active = self.docs.len() - 1;
                        }
                        Err(e) => self.message("Show the image in hex", e.to_string()),
                    },
                    _ => self.message("Show the image in hex", crate::i18n::tr("The image is larger than the 1 GB that can be shown in hex.").into()),
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{app_with, draw};

    fn fixture_file(name: &str) -> PathBuf {
        let bytes = crate::media::tests::fixture(name);
        // Each call gets its own folder, so tests running at once don't write over each other's files.
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("limoniter-image-{}-{call}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn an_image_opens_as_a_browser_and_its_files_open_read_only_with_their_previews() {
        let (mut app, ctx) = app_with("");
        let path = fixture_file("nested.zip");
        assert!(app.open_path(&path));
        let browser = app.docs[app.active].browser.as_mut().expect("a ZIP opens in a browser");
        assert_eq!(browser.place(), "nested.zip");
        // The folder, then the disk inside it, then the program on the disk.
        assert!(browser.open(0).is_none());
        assert_eq!(browser.place(), "nested.zip \u{203A} disks");
        assert!(browser.open(0).is_none(), "the D64 opens a level further in");
        assert_eq!(browser.place(), "nested.zip \u{203A} disks \u{203A} test.d64");
        let (name, bytes) = browser.open(0).unwrap().unwrap();
        assert_eq!(name, "HELLO.prg");
        let place = browser.place();
        let doc = Document::from_image_file(format!("{place} \u{203A} {name}"), bytes.clone(), None);
        assert!(doc.text.read_only);
        assert!(doc.hex_mode, "a program is binary, so it opens in hex");
        assert_eq!(doc.name(), "nested.zip \u{203A} disks \u{203A} test.d64 \u{203A} HELLO.prg");
        app.docs.push(doc);
        app.active = app.docs.len() - 1;
        app.doc().preview_view = settings::PreviewView::Split;
        draw(&mut app, &ctx, Vec::new());
        assert!(app.preview_blocks.iter().any(|b| b.kind == preview::BlockKind::Code && b.spans[0].text.contains("10 PRINT\"HI\"")), "the BASIC listing works on it");
        // Up goes back out, a level at a time.
        let index = app.docs.iter().position(|d| d.browser.is_some()).unwrap();
        let browser = app.docs[index].browser.as_mut().unwrap();
        assert!(browser.up());
        assert_eq!(browser.place(), "nested.zip \u{203A} disks");
        assert!(browser.up() && !browser.up());
    }

    #[test]
    fn risc_os_applications_have_their_icons_and_files_go_out_with_their_types() {
        for (path, bytes) in crate::media::write::riscos::tests::real_discs() {
            let volume = media::open(std::sync::Arc::new(bytes), "t.adf").unwrap();
            let top = volume.list(None).unwrap();
            for entry in top.iter().filter(|e| e.is_dir) {
                assert_eq!(entry.kind == media::riscos::APPLICATION, entry.name.starts_with('!'), "{} {}", path.display(), entry.name);
                if entry.kind == media::riscos::APPLICATION {
                    println!("{}: {} {:?}", path.display(), entry.name, application_icon(&*volume, entry).map(|p| (p.width, p.height)));
                }
            }
        }
        let (mut app, ctx) = app_with("");
        let dir = std::env::temp_dir().join(format!("limoniter-riscos-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.adf");
        std::fs::write(&path, crate::archimedes_run::disc("Demo", 0xFFB, &crate::basic_more::tokenise_basic_v(&["PRINT 1"]).unwrap()).unwrap()).unwrap();
        assert!(app.open_path(&path));
        let browser = app.docs[app.active].browser.as_mut().unwrap();
        browser.load_icons(&ctx);
        assert!(browser.icons.as_ref().unwrap().1[0].is_none(), "it has no !Sprites");
        assert!(browser.open(0).is_none(), "the application opens as a folder");
        let names: Vec<_> = (0..2).map(|i| browser.take_to_save(i).unwrap()).map(|(name, _, when)| (name, when.is_some())).collect();
        assert_eq!(names, [("!Run,feb".to_string(), true), ("!RunImage,ffb".to_string(), true)]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_hp150_disk_with_a_damaged_first_sector_opens_and_offers_a_repaired_copy() {
        let dir = std::env::temp_dir().join(format!("limoniter-hp150-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = media::hp150::tests::disk();
        let mut bad = good.clone();
        bad[..256].fill(0xE5);
        std::fs::write(dir.join("bad.img"), &bad).unwrap();
        let (mut app, _ctx) = crate::app::tests::app_with("");
        assert!(app.open_path(&dir.join("bad.img")));
        let index = app.active;
        let browser = app.docs[index].browser.as_ref().expect("it opens as a disk");
        assert!(browser.hp150 && browser.repair.as_ref().is_some_and(|r| r.0.contains("2 files")));
        app.repair_open_image(index);
        assert_eq!(std::fs::read(dir.join("bad (repaired).img")).unwrap(), good);
        assert_eq!(std::fs::read(dir.join("bad.img")).unwrap(), bad, "the image itself isn't changed");
        assert!(app.docs[app.active].browser.as_ref().unwrap().repair.is_none(), "the copy has nothing to repair");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_amiga_disk_offers_a_repaired_copy_that_takes_the_missing_files_back() {
        let dir = std::env::temp_dir().join(format!("limoniter-repair-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut writer = crate::media::write::writer("game.adf", crate::media::write::Blank::AmigaDd.make("GAME")).unwrap();
        for (name, bytes) in [("Intro", vec![7u8; 3000]), ("Level1", vec![9u8; 5000])] {
            writer.add(None, &crate::media::write::Addition { name: name.into(), bytes, ..Default::default() }).unwrap();
        }
        let image = dir.join("game.adf");
        std::fs::write(&image, writer.bytes()).unwrap();
        let (mut app, ctx) = crate::app::tests::app_with("");
        // A clean disk has nothing to repair.
        assert!(app.open_path(&image));
        assert!(app.docs[app.active].browser.as_ref().unwrap().repair.is_none());
        // Its Level1 has a sector that couldn't be read.
        let volume = media::open_file(&image).unwrap();
        let level1 = volume.list(None).unwrap().into_iter().find(|e| e.name == "Level1").unwrap();
        let hit = volume.extents(&level1).unwrap()[1].0;
        media::damage::keep_beside(&image, &[media::damage::Gap { place: "track 1 sector 3".into(), at: hit, len: 512 }]).unwrap();
        let mut app = crate::app::tests::app_with("").0;
        assert!(app.open_path(&image));
        let index = app.active;
        let (preview, asking, _) = app.docs[index].browser.as_ref().unwrap().repair.clone().expect("the button is offered");
        assert!(preview.contains("Level1") && !asking, "{preview}");
        app.docs[index].browser.as_mut().unwrap().repair.as_mut().unwrap().1 = true;
        for _ in 0..3 {
            ctx.run_ui(crate::app::tests::input(Vec::new()), |ui| app.draw_frame(ui)).textures_delta.clear();
        }
        app.repair_open_image(index);
        let copy = dir.join("game (repaired).adf");
        assert!(copy.is_file() && dir.join("game (repaired).txt").is_file());
        assert!(std::fs::read_to_string(dir.join("game (repaired).txt")).unwrap().contains("Level1 (5000 bytes)"));
        assert!(!media::damage::side_file(&copy).exists());
        // The copy is open, with the file gone; the file is added back from another source.
        let browser = app.docs[app.active].browser.as_ref().unwrap();
        assert_eq!(app.docs[app.active].path.as_deref(), Some(copy.as_path()));
        assert!(browser.repair.is_none());
        let source = dir.join("Level1");
        std::fs::write(&source, vec![9u8; 5000]).unwrap();
        assert!(app.drop_on_image(&[source]));
        let browser = app.docs[app.active].browser.as_mut().unwrap();
        assert_eq!(browser.pending.len(), 1);
        browser.act(EditAction::ConfirmAdd);
        assert!(browser.pending.is_empty(), "{:?}", browser.pending.iter().map(|p| p.problem.clone()).collect::<Vec<_>>());
        let volume = media::open_file(&copy).unwrap();
        let level1 = volume.list(None).unwrap().into_iter().find(|e| e.name == "Level1").expect("Level1 is back");
        assert_eq!(volume.read(&level1).unwrap(), vec![9u8; 5000]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_image_tab_is_not_taken_for_changed_and_reloads_as_a_browser() {
        let (mut app, _ctx) = app_with("");
        let path = fixture_file("ofs.adf");
        assert!(app.open_path(&path));
        let index = app.active;
        assert!(app.docs[index].disk_stamp.is_some(), "its size and time are noted when it opens");
        assert_eq!(file_stamp(&path), app.docs[index].disk_stamp, "so coming back to the window doesn't ask to reload it");
        let fresh = app.reopened(index, &path).unwrap();
        assert!(fresh.browser.is_some() && !fresh.hex_mode, "a reload opens it in the browser again, not as bytes");
    }

    #[test]
    fn files_off_an_amiga_disk_read_in_the_amiga_preset_and_programs_stay_binary() {
        let (mut app, _ctx) = app_with("");
        assert!(app.open_path(&fixture_file("ofs.adf")));
        let browser = app.docs[app.active].browser.as_mut().unwrap();
        let top: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
        let at = |name: &str| top.iter().position(|n| n == name).unwrap();
        let hello = at("hello.txt");
        let (name, bytes) = browser.open(hello).unwrap().unwrap();
        let doc = Document::from_image_file(name, bytes, browser.text_preset(hello));
        assert_eq!(doc.text.format.preset, Some(media::AMIGA_TEXT_PRESET));
        assert_eq!(doc.text.format.charset.id, "amiga-text");
        assert!(!doc.hex_mode);
        let big = at("big.bin");
        let (name, bytes) = browser.open(big).unwrap().unwrap();
        let doc = Document::from_image_file(name, bytes, browser.text_preset(big));
        assert!(doc.hex_mode, "a binary file still opens in hex");
        // In a folder, a file with no ending at all.
        assert!(browser.open(at("docs")).is_none());
        let (name, bytes) = browser.open(0).unwrap().unwrap();
        let doc = Document::from_image_file(name, bytes, browser.text_preset(0));
        assert_eq!(doc.text.format.preset, Some(media::AMIGA_TEXT_PRESET));
        // Other images leave it to the bytes.
        assert!(app.open_path(&fixture_file("fat12.img")));
        let browser = app.docs[app.active].browser.as_ref().unwrap();
        assert!((0..browser.level().entries.len()).all(|i| browser.text_preset(i).is_none()));
    }

    #[test]
    fn a_document_on_a_disk_offers_to_convert_and_opens_as_its_text() {
        let (mut app, ctx) = app_with("");
        let path = std::env::temp_dir().join(format!("limoniter-letters-{}.imd", std::process::id()));
        std::fs::write(&path, crate::media::tests::hp150_imd_with_letter()).unwrap();
        assert!(app.open_path(&path));
        let browser = app.docs[app.active].browser.as_mut().unwrap();
        let names: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
        let letter = names.iter().position(|n| n == "HELLO.TXT").unwrap();
        assert_eq!(browser.document_kind(letter).0, Some(legacy_docs::Kind::WordStar));
        let other = names.iter().position(|n| n == "NAMELESS").unwrap();
        assert_eq!(browser.document_kind(other).0, None, "plain bytes aren't a document");
        browser.selected = Some(letter);
        draw(&mut app, &ctx, Vec::new());
        // Opening it as text: what the Convert menu's first item does.
        let index = app.active;
        let browser = app.docs[index].browser.as_mut().unwrap();
        let (name, bytes) = browser.take(letter).unwrap();
        let doc = legacy_docs::convert(legacy_docs::detect(&name, &bytes).unwrap(), &bytes).unwrap();
        assert_eq!(Target::Text.write(&doc), "Dear Dad,\nThe deck chairs are late again.\n");
        assert_eq!(Target::Markdown.write(&doc), "Dear Dad,\\\nThe deck chairs are <u>late</u> again.\n");
    }

    /// A disk image of this kind with each file put on it, written to a folder of its own.
    fn image_with(folder: &str, kind: crate::media::write::Blank, name: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
        let mut writer = crate::media::write::writer(name, kind.make("DOCS")).unwrap();
        for (file, bytes) in files {
            let addition = writer.guess(file, bytes);
            writer.add(None, &addition).unwrap();
        }
        let dir = std::env::temp_dir().join(format!("limoniter-test-data-legacy24-{}-{folder}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, writer.bytes()).unwrap();
        path
    }

    #[test]
    fn view_on_a_bbc_disk_and_speedscript_on_a_c64_disk_are_found_and_converted_in_a_batch() {
        use crate::media::write::Blank;
        let (mut app, _ctx) = app_with("");
        let view = legacy_docs::view_sample();
        let speed = legacy_docs::speedscript_sample();
        for (folder, blank, image, file, bytes, kind) in [("bbc", Blank::BbcSsd40, "docs.ssd", "LETTER", view, legacy_docs::Kind::AcornView), ("c64", Blank::D64, "docs.d64", "NOTE", speed, legacy_docs::Kind::SpeedScript)] {
            let path = image_with(folder, blank, image, &[(file, bytes), ("JUNK", b"nothing in particular, just a few words".to_vec())]);
            assert!(app.open_path(&path));
            let browser = app.docs[app.active].browser.as_mut().unwrap();
            let names: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
            let found = names.iter().position(|n| n.contains(file)).unwrap();
            assert_eq!(browser.document_kind(found).0, Some(kind), "{image}");
            let junk = names.iter().position(|n| n.contains("JUNK")).unwrap();
            assert_eq!(browser.document_kind(junk).0, None);
            // What the batch button hands the converter: every recognised file, and the junk is left out.
            let documents: Vec<(String, Result<Vec<u8>, String>)> = (0..names.len()).filter_map(|i| browser.take(i).ok()).filter(|(n, b)| legacy_docs::detect(n, b).is_some()).map(|(n, b)| (n, Ok(b))).collect();
            assert_eq!(documents.len(), 1, "{names:?}");
            let out = path.parent().unwrap().join("out");
            std::fs::create_dir_all(&out).unwrap();
            let reports = legacy_docs::batch::convert_all(documents, &out);
            assert!(reports[0].outcome.is_ok(), "{:?}", reports[0].outcome);
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
            let _ = std::fs::remove_dir_all(path.parent().unwrap());
        }
    }

    /// Gives a file on a ProDOS image the file type and auxiliary type of an AppleWorks document, as the image's
    /// writer has no kinds for them: the entry is found in the volume directory by its name.
    fn set_prodos_type(path: &std::path::Path, name: &str, kind: u8, aux: u16) {
        let mut image = std::fs::read(path).unwrap();
        let directory = 2 * 512;
        let mut found = false;
        for block in 0..4 {
            let start = directory + block * 512;
            if image[start + 2] == 0 && block > 0 {
                break;
            }
            for slot in 0..13 {
                let at = start + 4 + slot * 0x27;
                let length = usize::from(image[at] & 15);
                if length > 0 && image[at] >> 4 != 0xF && &image[at + 1..at + 1 + length] == name.as_bytes() {
                    image[at + 0x10] = kind;
                    image[at + 0x1F] = aux as u8;
                    image[at + 0x20] = (aux >> 8) as u8;
                    found = true;
                }
            }
        }
        assert!(found, "{name} isn't in the directory");
        std::fs::write(path, image).unwrap();
    }

    #[test]
    fn atariwriter_on_an_atr_and_appleworks_on_prodos_are_found_with_their_types_and_converted() {
        use crate::media::write::Blank;
        let (mut app, _ctx) = app_with("");
        let cases = [
            ("atari", Blank::Atari90, "docs.atr", "LETTER", legacy_docs::atariwriter_sample(), legacy_docs::Kind::AtariWriter, None),
            ("awp", Blank::AppleProdos, "docs.po", "LETTER", legacy_docs::appleworks_sample(), legacy_docs::Kind::AppleWorks, Some((0x1A, 0x0000))),
            ("awgs", Blank::AppleProdos800, "docs.po", "NOTES", legacy_docs::awgs_sample(), legacy_docs::Kind::AppleWorksGs, Some((0x50, 0x8010))),
        ];
        for (folder, blank, image, file, bytes, kind, typed) in cases {
            let path = image_with(folder, blank, image, &[(file, bytes), ("JUNK", b"nothing in particular, just a few words".to_vec())]);
            if let Some((file_type, aux)) = typed {
                set_prodos_type(&path, file, file_type, aux);
            }
            assert!(app.open_path(&path));
            let browser = app.docs[app.active].browser.as_mut().unwrap();
            let names: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
            let found = names.iter().position(|n| n.contains(file)).unwrap();
            assert_eq!(browser.document_kind(found).0, Some(kind), "{image} {names:?}");
            if let Some((file_type, aux)) = typed {
                let entry = &browser.level().entries[found];
                assert!(entry.detail.contains(&format!("type ${file_type:02X}, aux ${aux:04X}")), "{}", entry.detail);
                assert!(entry.open_name.ends_with(if file_type == 0x1A { ".awp" } else { ".gwp" }), "{}", entry.open_name);
            }
            let junk = names.iter().position(|n| n.contains("JUNK")).unwrap();
            assert_eq!(browser.document_kind(junk).0, None);
            let documents: Vec<(String, Result<Vec<u8>, String>)> = (0..names.len()).filter_map(|i| browser.take(i).ok()).filter(|(n, b)| legacy_docs::detect(n, b).is_some()).map(|(n, b)| (n, Ok(b))).collect();
            assert_eq!(documents.len(), 1, "{names:?}");
            let out = path.parent().unwrap().join("out");
            std::fs::create_dir_all(&out).unwrap();
            let reports = legacy_docs::batch::convert_all(documents, &out);
            assert!(reports[0].outcome.is_ok(), "{:?}", reports[0].outcome);
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
            let _ = std::fs::remove_dir_all(path.parent().unwrap());
        }
    }

    #[test]
    fn wordstar_5_and_windows_write_files_on_a_dos_disk_are_found_and_converted() {
        use crate::media::write::Blank;
        let (mut app, _ctx) = app_with("");
        let ws = legacy_docs::wordstar::tests::sample5();
        let write = legacy_docs::windows_write::tests::sample();
        let path = image_with("dos", Blank::PcFloppy720, "docs.img", &[("LETTER.WS", ws), ("NOTE.WRI", write), ("JUNK.TXT", b"nothing in particular, just a few words".to_vec())]);
        assert!(app.open_path(&path));
        let browser = app.docs[app.active].browser.as_mut().unwrap();
        let names: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
        let at = |what: &str| names.iter().position(|n| n.contains(what)).unwrap();
        assert_eq!(browser.document_kind(at("LETTER")).0, Some(legacy_docs::Kind::WordStar));
        assert_eq!(browser.document_kind(at("NOTE")).0, Some(legacy_docs::Kind::WindowsWrite));
        assert_eq!(browser.document_kind(at("JUNK")).0, None);
        // The bytes come out of the disk whole, so the readers see what they were given.
        let (_, bytes) = browser.take(at("NOTE")).unwrap();
        assert_eq!(bytes, legacy_docs::windows_write::tests::sample());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_browser_tab_never_saves_over_its_image() {
        let (mut app, ctx) = app_with("");
        let path = fixture_file("test.d64");
        let before = std::fs::read(&path).unwrap();
        assert!(app.open_path(&path));
        draw(&mut app, &ctx, Vec::new());
        assert!(!app.save(app.active));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Something that only looks like an image by its ending opens as a file.
        let fake = path.with_file_name("data.bin");
        std::fs::write(&fake, b"not a cd").unwrap();
        assert!(app.open_path(&fake));
        assert!(app.docs[app.active].browser.is_none());
    }

    #[test]
    fn locoscript_on_a_pcw_disc_and_quill_on_a_microdrive_are_found_and_converted() {
        use crate::media::write::Blank;
        let (_, loco, quill) = legacy_docs::spectrum_pcw_ql_samples();
        // The PCW's discs are the +3's CP/M format; the QL names its files with an underscore, as letter_doc.
        for (folder, blank, image, file, bytes, kind) in [("pcw", Blank::Plus3, "docs.dsk", "DOCUMENT.000", loco, legacy_docs::Kind::LocoScript), ("ql", Blank::QlMicrodrive, "docs.mdv", "letter_doc", quill, legacy_docs::Kind::Quill)] {
            let path = image_with(&format!("b-{folder}"), blank, image, &[(file, bytes.clone()), ("JUNK", b"nothing in particular, just a few words".to_vec())]);
            let (mut app, _ctx) = app_with("");
            assert!(app.open_path(&path));
            let browser = app.docs[app.active].browser.as_mut().unwrap();
            let names: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
            let found = names.iter().position(|n| n.to_lowercase().contains(&file.to_lowercase())).unwrap_or_else(|| panic!("{names:?}"));
            let (name, taken) = browser.take(found).unwrap();
            assert_eq!(taken, bytes, "{image}: the file comes out byte for byte");
            assert_eq!(browser.document_kind(found).0, Some(kind), "{image}");
            let doc = legacy_docs::convert(kind, &taken).unwrap();
            assert!(!doc.blocks.is_empty(), "{name}");
            let _ = std::fs::remove_dir_all(path.parent().unwrap());
        }
    }

    #[test]
    fn a_tasword_text_file_on_a_tape_is_a_code_file_found_as_a_suspected_document() {
        let (tasword, _, _) = legacy_docs::spectrum_pcw_ql_samples();
        let block = |flag: u8, data: &[u8]| {
            let mut body = vec![flag];
            body.extend_from_slice(data);
            body.push(body.iter().fold(0, |a, b| a ^ b));
            let mut out = (body.len() as u16).to_le_bytes().to_vec();
            out.extend(body);
            out
        };
        // The header as Tasword Two writes it: CODE, the name, the length, and 32000 where the text buffer is.
        let mut header = vec![3u8];
        header.extend(b"tutor     ");
        header.extend((tasword.len() as u16).to_le_bytes());
        header.extend(32000u16.to_le_bytes());
        header.extend(0u16.to_le_bytes());
        let tape = [block(0, &header), block(255, &tasword)].concat();
        let dir = std::env::temp_dir().join(format!("limoniter-test-data-legacy24b-{}-tape", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tasword.tap");
        std::fs::write(&path, tape).unwrap();
        let (mut app, _ctx) = app_with("");
        assert!(app.open_path(&path));
        let browser = app.docs[app.active].browser.as_mut().unwrap();
        let names: Vec<String> = browser.level().entries.iter().map(|e| e.name.clone()).collect();
        let found = names.iter().position(|n| n.contains("tutor")).unwrap();
        let (name, bytes) = browser.take(found).unwrap();
        assert_eq!(bytes, tasword, "the CODE block's bytes are handed out as they are");
        let probe = legacy_docs::probe(&name, &bytes).unwrap();
        assert_eq!((probe.kind, probe.confidence), (legacy_docs::Kind::Tasword, legacy_docs::Confidence::Medium), "{}", probe.evidence);
        assert!(legacy_docs::convert(probe.kind, &bytes).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A tape of one CODE file, in its own folder, so two tapes can share a name.
    fn tape_file(folder: &str) -> PathBuf {
        let block = |flag: u8, data: &[u8]| {
            let mut body = vec![flag];
            body.extend_from_slice(data);
            body.push(body.iter().fold(0, |a, b| a ^ b));
            let mut out = (body.len() as u16).to_le_bytes().to_vec();
            out.extend(body);
            out
        };
        let mut header = vec![3u8];
        header.extend(b"CODE      ");
        header.extend(4u16.to_le_bytes());
        header.extend(32768u16.to_le_bytes());
        header.extend(0u16.to_le_bytes());
        let tape = [block(0, &header), block(255, &[1, 2, 3, 4])].concat();
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("limoniter-tapelight-{}-{call}-{folder}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.tap");
        std::fs::write(&path, tape).unwrap();
        path
    }

    #[test]
    fn a_tape_tab_shows_where_its_own_machine_has_got_to_and_no_other_tab_does() {
        // At the real speed, so the header and its data take seconds to play.
        let (mut app, ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\ntape_real_speed=1\n");
        assert!(app.open_path(&tape_file("a")));
        let first = app.docs[app.active].id;
        assert!(app.open_path(&tape_file("b")));
        let second = app.docs[app.active].id;
        assert_ne!(first, second);
        // The first tape is run, whichever file is chosen in it.
        app.active = app.docs.iter().position(|d| d.id == first).unwrap();
        app.run_on_machine();
        assert!(app.running.sessions.iter().any(|s| matches!(s.kind, run_host::SessionKind::BuiltIn { doc_id, .. } if doc_id == first)), "the tape runs in the built-in Spectrum");
        let Some(run_host::SessionKind::BuiltIn { machine, .. }) = app.running.sessions.iter_mut().map(|s| &mut s.kind).next() else { panic!() };
        for _ in 0..400 {
            machine.frame().unwrap();
        }
        assert!(app.tape_spot_of(first).is_some_and(|s| s.block <= 1 && s.loading), "the tape is on its header or data, in the first tab");
        assert!(app.tape_spot_of(second).is_none(), "and a tape of the same name in another tab shows nothing");
        // Drawing the tab with the highlight and the progress bars doesn't upset it.
        draw(&mut app, &ctx, Vec::new());
    }

    #[test]
    fn a_tape_tab_shows_each_files_loading_as_a_bar_while_its_tape_runs() {
        let (mut app, ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\ntape_real_speed=1\n");
        ctx.enable_accesskit();
        assert!(app.open_path(&tape_file("bars")));
        let id = app.docs[app.active].id;
        let column = |app: &mut Limoniter| {
            let output = draw(app, &ctx, Vec::new());
            crate::access::tests::find(&crate::access::tests::nodes(&output), egui::accesskit::Role::Label, "Loaded").is_some()
        };
        assert!(!column(&mut app), "no Loaded column before the tape runs");
        app.run_on_machine();
        let Some(run_host::SessionKind::BuiltIn { machine, .. }) = app.running.sessions.iter_mut().map(|s| &mut s.kind).next() else { panic!() };
        // Into the header's pilot tone: part loaded.
        for _ in 0..150 {
            machine.frame().unwrap();
        }
        let spot = app.tape_spot_of(id).expect("the tape is going");
        let part = spot.file_progress(0, 1);
        assert!(part > 0.0 && part < 1.0, "{part}");
        assert!(column(&mut app), "the column of bars is there while it runs");
        let output = draw(&mut app, &ctx, Vec::new());
        let bars: Vec<String> = crate::access::tests::nodes(&output).iter().filter(|(_, n)| n.role() == egui::accesskit::Role::ProgressIndicator).filter_map(|(_, n)| n.label().map(str::to_string)).collect();
        assert!(bars.iter().any(|b| b.ends_with("% loaded") && b != "0% loaded" && b != "100% loaded"), "a bar part-way, read out: {bars:?}");
    }
}

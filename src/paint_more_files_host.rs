//! The small boxes of Paint's other files: which kind of Workbench icon to save, File, Export, Amiga sprites, SVG and
//! PDF pictures, the SHAM picture, and File, Save into a disk image. Each asks only what the file needs; the files
//! themselves are made by `paint::icon_file`, `sprite_out`, `svg_pdf`, `sham` and `adf_save`.

use super::*;
use crate::amiga_icon::Make;
use crate::amiga_planar::Chipset;
use crate::i18n::{tf, tr};
use crate::paint::page::Page;
use crate::paint::svg_pdf::Paper;
use crate::paint::{adf_save, icon_file, sham, sprite_out, svg_pdf};

/// What a frame of a box ended in.
pub(super) enum MoreReply {
    Stay,
    Close,
    /// Make the file.
    Go,
    /// Choose the disk image to save into.
    PickDisk,
    /// Make a new blank disk image to save into.
    NewDisk,
}

pub(super) struct IconBox {
    path: PathBuf,
    make: Make,
    /// The kind the picture was made as (by its New picture preset), listed first.
    matching: Option<Make>,
}

/// Whose sprites they are: AAA's have control words of their own, and widths.
#[derive(Clone, Copy, PartialEq)]
enum SpriteChips {
    Ocs,
    Aga,
    Aaa,
}

pub(super) struct SpriteBox {
    chips: SpriteChips,
    /// For AAA's, how many pixels across, and whether they're as fine as high resolution's.
    wide: usize,
    fine: bool,
    source: bool,
    label: String,
}

pub(super) struct PdfBox {
    paper: u8,
    dpi: f32,
}

pub(super) struct DiskBox {
    disk: Option<(PathBuf, Vec<u8>)>,
    folders: Vec<String>,
    folder: String,
    name: String,
    icon: bool,
}

/// Which box it is, and what it has chosen so far.
pub(super) enum MoreState {
    Icon(IconBox),
    Sprites(SpriteBox),
    Svg { scale: usize },
    Pdf(PdfBox),
    Disk(DiskBox),
}

impl DiskBox {
    #[cfg(test)]
    pub(super) fn set_disk(&mut self, path: PathBuf, bytes: Vec<u8>) {
        self.folders = adf_save::folders(&bytes).unwrap_or_default();
        self.disk = Some((path, bytes));
    }

    #[cfg(test)]
    pub(super) fn set_folder(&mut self, folder: &str) {
        self.folder = folder.to_string();
    }
}

impl MoreState {
    /// Saving an icon to `path`, as the kind it has now or Workbench 2's four colours.
    pub(super) fn icon(path: PathBuf, page: &Page) -> MoreState {
        // The kind the file there already is; failing that the kind the picture was made as; failing that Workbench 2's.
        let make = std::fs::read(&path).ok().and_then(|b| icon_file::make_of(&b)).or_else(|| icon_file::make_for_format(&page.format)).unwrap_or(Make::Classic4);
        MoreState::Icon(IconBox { path, make, matching: icon_file::make_for_format(&page.format) })
    }

    pub(super) fn sprites(page: &Page, stem: &str) -> MoreState {
        // AAA's pictures begin as AAA's sprites, of the width that one of them would do for.
        let chips = if page.format.group == "Amiga AAA" { SpriteChips::Aaa } else { SpriteChips::Ocs };
        let wide = sprite_out::AAA_WIDTHS.into_iter().find(|&wide| wide >= page.width).unwrap_or(128);
        MoreState::Sprites(SpriteBox { chips, wide, fine: true, source: false, label: if stem.is_empty() { "sprite".into() } else { stem.to_string() } })
    }

    pub(super) fn svg() -> MoreState {
        MoreState::Svg { scale: 8 }
    }

    pub(super) fn pdf() -> MoreState {
        MoreState::Pdf(PdfBox { paper: 0, dpi: 300.0 })
    }

    pub(super) fn disk(stem: &str) -> MoreState {
        MoreState::Disk(DiskBox { disk: None, folders: Vec::new(), folder: String::new(), name: if stem.is_empty() { "picture".into() } else { stem.to_string() }, icon: true })
    }

    fn title(&self) -> &'static str {
        match self {
            MoreState::Icon(_) => tr("Save as a Workbench icon"),
            MoreState::Sprites(_) => tr("Export Amiga sprites"),
            MoreState::Svg { .. } => tr("Export an SVG picture"),
            MoreState::Pdf(_) => tr("Export a PDF"),
            MoreState::Disk(_) => tr("Save into a disk image"),
        }
    }
}

fn buttons(ui: &mut egui::Ui, go: &str, enabled: bool) -> MoreReply {
    let mut reply = MoreReply::Stay;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(enabled, egui::Button::new(go)).clicked() {
            reply = MoreReply::Go;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = MoreReply::Close;
        }
    });
    reply
}

/// The box's contents; what was asked of it.
pub(super) fn more_ui(ui: &mut egui::Ui, state: &mut MoreState, page: &Page) -> MoreReply {
    match state {
        MoreState::Icon(b) => {
            ui.label(tr("Which kind of icon should this be? The layer called \"selected\", if there is one, is how the icon looks when it is picked."));
            ui.add_space(4.0);
            let first = b.matching.into_iter().chain(Make::ALL.into_iter().filter(|m| Some(*m) != b.matching));
            for make in first {
                ui.radio_value(&mut b.make, make, tr(make.name()));
            }
            buttons(ui, tr("Save"), true)
        }
        MoreState::Sprites(b) => {
            let fine = sprite_out::supports(page);
            if fine {
                let n = if b.chips == SpriteChips::Aaa { sprite_out::aaa_count(page, b.wide) } else { page.width.div_ceil(16) * if page.palette.len() > 4 { 2 } else { 1 } };
                let (w, h) = (page.width, page.height);
                let attached = page.palette.len() > 4;
                ui.label(if attached { tf!("{w} by {h} pixels: {n} sprites, attached in pairs for 15 colours.") } else { tf!("{w} by {h} pixels: {n} sprites, 3 colours each.") });
                ui.label(tr("Colour 0 is see-through."));
            } else {
                ui.colored_label(ui.visuals().error_fg_color, tr("Sprites are made from a picture of 16 colours or fewer, in a palette."));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr("Save as"));
                ui.selectable_value(&mut b.source, false, tr("A binary file"));
                ui.selectable_value(&mut b.source, true, tr("Assembler source (dc.w)"));
            });
            ui.horizontal(|ui| {
                ui.label(tr("Made for"));
                ui.selectable_value(&mut b.chips, SpriteChips::Ocs, tr("OCS and ECS"));
                ui.selectable_value(&mut b.chips, SpriteChips::Aga, tr("AGA"));
                ui.selectable_value(&mut b.chips, SpriteChips::Aaa, "AAA");
            });
            if b.chips == SpriteChips::Aaa {
                ui.horizontal(|ui| {
                    ui.label(tr("Pixels wide"));
                    for wide in sprite_out::AAA_WIDTHS {
                        ui.selectable_value(&mut b.wide, wide, wide.to_string());
                    }
                    ui.checkbox(&mut b.fine, tr("Fine pixels")).on_hover_text(tr("As small as those of 640x480. Otherwise each is two of them across, for 320x240."));
                });
            }
            if b.source {
                ui.horizontal(|ui| {
                    ui.label(tr("Label"));
                    ui.add(egui::TextEdit::singleline(&mut b.label).desired_width(160.0));
                });
            }
            buttons(ui, tr("Save\u{2026}"), fine)
        }
        MoreState::Svg { scale } => {
            ui.label(tr("Every colour's pixels become rectangles, runs joined, drawn with crisp edges. The pixel's shape is kept."));
            ui.horizontal(|ui| {
                ui.label(tr("Size of a pixel"));
                let mut s = *scale as u32;
                ui.add(egui::DragValue::new(&mut s).range(1..=256));
                *scale = s as usize;
            });
            let (w, h) = (page.width * *scale, page.height * *scale);
            ui.label(tf!("The picture will be {w} by {h} units across and down before the pixel shape."));
            buttons(ui, tr("Save\u{2026}"), true)
        }
        MoreState::Pdf(b) => {
            ui.label(tr("The picture is an image on one page."));
            ui.horizontal(|ui| {
                ui.label(tr("Page"));
                ui.selectable_value(&mut b.paper, 0, tr("A4"));
                ui.selectable_value(&mut b.paper, 1, tr("Letter"));
                ui.selectable_value(&mut b.paper, 2, tr("The picture's own size"));
            });
            if b.paper == 2 {
                ui.horizontal(|ui| {
                    ui.label(tr("Dots an inch"));
                    ui.add(egui::DragValue::new(&mut b.dpi).range(1.0..=2400.0));
                });
            } else {
                ui.label(tr("It is as large as fits, inside a margin, and centred."));
            }
            buttons(ui, tr("Save\u{2026}"), true)
        }
        MoreState::Disk(b) => {
            let mut reply = MoreReply::Stay;
            ui.horizontal(|ui| {
                match &b.disk {
                    Some((path, _)) => ui.label(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    None => ui.label(tr("No disk image chosen yet.")),
                };
                if ui.button(tr("Choose a disk image\u{2026}")).clicked() {
                    reply = MoreReply::PickDisk;
                }
                if ui.button(tr("New blank disk\u{2026}")).clicked() {
                    reply = MoreReply::NewDisk;
                }
            });
            egui::Grid::new("paint-disk-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Folder"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut b.folder).desired_width(180.0).hint_text(tr("the top of the disk")));
                    if !b.folders.is_empty() {
                        egui::ComboBox::from_id_salt("paint-disk-folders").selected_text(tr("Folders on the disk")).show_ui(ui, |ui| {
                            for f in &b.folders {
                                ui.selectable_value(&mut b.folder, f.clone(), f);
                            }
                        });
                    }
                });
                ui.end_row();
                ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut b.name).desired_width(180.0));
                ui.end_row();
            });
            ui.checkbox(&mut b.icon, tr("Add a project icon beside it"));
            ui.label(tr("The picture is saved as an IFF picture. A folder that isn't there is made, and a file of the same name is replaced."));
            let ready = b.disk.is_some() && !b.name.trim().is_empty();
            match buttons(ui, tr("Save"), ready) {
                MoreReply::Stay => reply,
                other => other,
            }
        }
    }
}

impl Limoniter {
    /// A box of this kind for the picture in front.
    pub(super) fn open_paint_more(&mut self, state: MoreState) {
        let index = self.active;
        if self.docs.get(index).is_some_and(|d| d.paint.is_some()) {
            self.paint_box = Some(Box::new(paint_files_host::FileBox::more(index, state)));
        }
    }

    pub(super) fn paint_more_title(state: &MoreState) -> &'static str {
        state.title()
    }

    /// The name of the picture's file without its ending, or empty.
    pub(super) fn paint_stem(&self, index: usize) -> String {
        self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn paint_page_of(&self, index: usize) -> Option<&Page> {
        self.docs.get(index).and_then(|d| d.paint.as_deref()).map(|t| &t.editor.page)
    }

    /// Writes a file, saying so when it can't; whether it was written.
    fn paint_put(&mut self, path: &Path, bytes: Result<Vec<u8>, String>) -> bool {
        match bytes.and_then(|b| crate::codec::write_file(path, &b).map_err(|e| e.to_string())) {
            Ok(()) => true,
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        }
    }

    /// Saves the picture as the icon the box chose, making the file the picture's own like any save.
    fn paint_icon_save(&mut self, index: usize, b: &IconBox) -> bool {
        let existing = std::fs::read(&b.path).ok();
        let Some(page) = self.paint_page_of(index) else { return false };
        let bytes = icon_file::icon_bytes(page, b.make, existing.as_deref());
        if !self.paint_put(&b.path, bytes) {
            return false;
        }
        if let Some(tab) = self.docs[index].paint.as_deref_mut() {
            tab.editor.mark_saved();
            tab.options_asked = true;
        }
        self.docs[index].path = Some(b.path.clone());
        self.note_recent_file(&b.path);
        true
    }

    /// A box's save dialog: where to put the file, named after the picture.
    fn paint_ask_path(&self, title: &str, stem: &str, ending: &str, filter: &str) -> Option<PathBuf> {
        crate::sys_dialogs::file_dialog().set_title(tr(title)).set_file_name(format!("{stem}.{ending}")).add_filter(tr(filter), &[ending]).save_file()
    }

    /// File, Export, SHAM picture: a HAM6 picture as sliced HAM, in an IFF file.
    pub(super) fn paint_export_sham(&mut self) {
        let index = self.active;
        let stem = self.paint_stem(index);
        let Some(page) = self.paint_page_of(index) else { return };
        let bytes = sham::sham_bytes(page);
        let Some(path) = self.paint_ask_path("Export a SHAM picture", &if stem.is_empty() { tr("Picture").to_string() } else { stem }, "iff", "IFF SHAM picture (sliced HAM)") else { return };
        self.paint_put(&path, bytes);
    }

    /// The box's reply: keep it open, finish, or do what it asked. Whether it stays open is put back in `paint_box`.
    pub(super) fn paint_more_reply(&mut self, mut b: Box<paint_files_host::FileBox>, reply: MoreReply) {
        let index = b.index();
        let Some(state) = b.more_mut() else { return };
        match reply {
            MoreReply::Stay => self.paint_box = Some(b),
            MoreReply::Close => {}
            MoreReply::PickDisk => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Choose a disk image")).add_filter(tr("Amiga disk image"), &["adf"]).pick_file()
                    && let MoreState::Disk(d) = state
                {
                    match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| adf_save::folders(&bytes).map(|f| (bytes, f))) {
                        Ok((bytes, folders)) => {
                            d.folders = folders;
                            d.disk = Some((path, bytes));
                        }
                        Err(e) => self.message("Limonite Paint", tf!("Couldn't use {}.\n\n{e}", path.display())),
                    }
                }
                self.paint_box = Some(b);
            }
            MoreReply::NewDisk => {
                if let Some(path) = self.paint_ask_path("Make a blank disk image", tr("Disk"), "adf", "Amiga disk image")
                    && let MoreState::Disk(d) = state
                {
                    let label = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let bytes = adf_save::blank_disk(crate::media::write::Blank::AmigaDdFfs, &label);
                    if self.paint_put(&path, Ok(bytes.clone())) {
                        crate::own_disks::add(&path);
                        d.folders.clear();
                        d.disk = Some((path, bytes));
                    }
                }
                self.paint_box = Some(b);
            }
            MoreReply::Go => {
                let done = match state {
                    MoreState::Icon(i) => {
                        let i = IconBox { path: i.path.clone(), make: i.make, matching: i.matching };
                        self.paint_icon_save(index, &i)
                    }
                    MoreState::Sprites(s) => self.paint_sprites_save(index, s),
                    MoreState::Svg { scale } => {
                        let scale = *scale;
                        self.paint_svg_save(index, scale)
                    }
                    MoreState::Pdf(p) => {
                        let (paper, dpi) = (p.paper, p.dpi);
                        self.paint_pdf_save(index, paper, dpi)
                    }
                    MoreState::Disk(d) => self.paint_disk_save(index, d),
                };
                if !done {
                    self.paint_box = Some(b);
                }
            }
        }
    }

    fn paint_sprites_save(&mut self, index: usize, s: &SpriteBox) -> bool {
        let stem = self.paint_stem(index);
        let chipset = if s.chips == SpriteChips::Aga { Chipset::Aga } else { Chipset::Ocs };
        let Some(page) = self.paint_page_of(index) else { return false };
        let (ending, filter) = if s.source { ("s", "Assembler source") } else { ("spr", "Amiga sprite data") };
        let bytes = match (s.chips == SpriteChips::Aaa, s.source) {
            (true, true) => sprite_out::aaa_source(page, s.wide, s.fine, &s.label).map(String::into_bytes),
            (true, false) => sprite_out::aaa(page, s.wide, s.fine).map(|sprites| sprites.concat()),
            (false, true) => sprite_out::source(page, chipset, &s.label).map(String::into_bytes),
            (false, false) => sprite_out::binary(page, chipset),
        };
        let Some(path) = self.paint_ask_path("Save Amiga sprites", &if stem.is_empty() { "sprite".into() } else { stem }, ending, filter) else { return false };
        self.paint_put(&path, bytes)
    }

    fn paint_svg_save(&mut self, index: usize, scale: usize) -> bool {
        let stem = self.paint_stem(index);
        let Some(page) = self.paint_page_of(index) else { return false };
        let text = svg_pdf::svg_text(page, scale).map(String::into_bytes);
        let Some(path) = self.paint_ask_path("Save an SVG picture", &if stem.is_empty() { tr("Picture").to_string() } else { stem }, "svg", "SVG picture") else { return false };
        self.paint_put(&path, text)
    }

    fn paint_pdf_save(&mut self, index: usize, paper: u8, dpi: f32) -> bool {
        let stem = self.paint_stem(index);
        let paper = match paper {
            0 => Paper::A4,
            1 => Paper::Letter,
            _ => Paper::Own(dpi),
        };
        let Some(page) = self.paint_page_of(index) else { return false };
        let bytes = svg_pdf::pdf_bytes(page, paper, &if stem.is_empty() { tr("Picture").to_string() } else { stem.clone() });
        let Some(path) = self.paint_ask_path("Save a PDF", &if stem.is_empty() { tr("Picture").to_string() } else { stem }, "pdf", "PDF document") else { return false };
        self.paint_put(&path, bytes)
    }

    fn paint_disk_save(&mut self, index: usize, d: &DiskBox) -> bool {
        let Some((path, disk)) = d.disk.clone() else { return false };
        let template = self.docs[index].paint.as_deref().and_then(|t| t.template.clone());
        let Some(page) = self.paint_page_of(index) else { return false };
        let bytes = adf_save::save_page_into(disk, &d.folder, &d.name, page, template.as_ref(), d.icon);
        self.paint_put(&path, bytes)
    }
}

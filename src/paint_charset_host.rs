//! Character sets in Limonite Paint: a set (Limoniter's own `.lfont`, Linux's `.psf`, X's `.bdf`, or one made new)
//! opens as a picture of its glyphs laid out in a grid, 16 across, so that all of Paint's tools paint across the whole
//! set; saving reads the grid back into glyphs. The Character set panel beside it shows the set typed out as a
//! machine will draw it, changes whole glyphs (flip, turn, shift, bold, italic, outline, shadow, underline) for those
//! selected or all of them, makes variants of the whole set as new sets, and compiles it for a machine, with a report of
//! where each glyph went (see `font_map`). The New character set box makes a set for a machine and kind.
#![allow(dead_code)]

use super::paint_screen::PaintTab;
use super::*;
use crate::font_files::{self, Export};
use crate::font_map::{self, Machine, TextMode};
use crate::font_sheet::{Op, SheetInfo};
use crate::i18n::{tf, tr};
use crate::lfont::{Font, Variant};
use crate::paint::format::Format;
use crate::paint::page::{Page, Surface};
use crate::paint::text::Face;

/// What the Character set panel keeps between frames.
pub(super) struct CharsetUi {
    text: String,
    scale: usize,
    /// The machine the preview and the report are for: its id; none for the font's own.
    pub(super) show_as: Option<&'static str>,
    report: Vec<String>,
    form: crate::table_gen::Form,
}

impl Default for CharsetUi {
    fn default() -> Self {
        CharsetUi { text: "Hello, World! 0123".into(), scale: 2, show_as: None, report: Vec::new(), form: crate::table_gen::Form::Z80 }
    }
}

/// What the new set starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    Generic,
    Blank,
    FontFile,
    Memory,
    Outline,
}

impl Start {
    const ALL: [Start; 5] = [Start::Generic, Start::Blank, Start::FontFile, Start::Memory, Start::Outline];

    fn name(self) -> &'static str {
        match self {
            Start::Generic => "Limoniter's generic 8\u{D7}8 font",
            Start::Blank => "Blank",
            Start::FontFile => "A font file\u{2026}",
            Start::Memory => "The font in a ROM or memory file\u{2026}",
            Start::Outline => "A TrueType or OpenType font on this computer",
        }
    }
}

/// The kinds of pixel a set can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PixelKind {
    OneBit,
    TwoBit,
    C64Multi,
    Next4,
    Next8,
}

impl PixelKind {
    const ALL: [PixelKind; 5] = [PixelKind::OneBit, PixelKind::TwoBit, PixelKind::C64Multi, PixelKind::Next4, PixelKind::Next8];

    fn name(self) -> &'static str {
        match self {
            PixelKind::OneBit => "1-bit (Spectrum, CPC, BBC, PC, MSX, Next's text tiles)",
            PixelKind::TwoBit => "2-bit, 4 colours (Game Boy, NES, CPC mode 1)",
            PixelKind::C64Multi => "C64 multicolour (4 double-wide pixels)",
            PixelKind::Next4 => "Next 4-bit tiles (16 colours)",
            PixelKind::Next8 => "Next 8-bit (256 colours)",
        }
    }

    pub(super) fn depth(self) -> u8 {
        match self {
            PixelKind::OneBit => 1,
            PixelKind::TwoBit | PixelKind::C64Multi => 2,
            PixelKind::Next4 => 4,
            PixelKind::Next8 => 8,
        }
    }
}

const SIZES: [(usize, usize); 5] = [(8, 8), (8, 16), (6, 8), (4, 8), (16, 16)];
const COUNTS: [usize; 4] = [96, 128, 256, 512];

pub(super) struct NewCharsetBox {
    /// Index into the machines' list, or none.
    pub(super) machine: Option<usize>,
    pub(super) kind: PixelKind,
    pub(super) size: (usize, usize),
    pub(super) count: usize,
    pub(super) machine_order: bool,
    pub(super) start: Start,
    pub(super) file: Option<(String, Vec<u8>)>,
    pub(super) candidates: Vec<font_map::Candidate>,
    pub(super) offset: usize,
    pub(super) faces: Vec<Face>,
    pub(super) face: usize,
    pub(super) error: Option<String>,
}

impl Default for NewCharsetBox {
    fn default() -> Self {
        let faces = crate::paint::text::font_list().into_iter().filter(|f| matches!(f, Face::Outline { .. })).collect();
        NewCharsetBox { machine: None, kind: PixelKind::OneBit, size: (8, 8), count: 256, machine_order: true, start: Start::Generic, file: None, candidates: Vec::new(), offset: 0, faces, face: 0, error: None }
    }
}

impl NewCharsetBox {
    fn machine(&self) -> Option<&'static Machine> {
        self.machine.and_then(|i| font_map::machines().get(i))
    }

    /// The font this box would make, or why it can't.
    fn font(&self) -> Result<Font, String> {
        let (w, h) = (self.size.0.clamp(1, 64), self.size.1.clamp(1, 64));
        let depth = self.kind.depth();
        let multi = self.kind == PixelKind::C64Multi;
        let machine = self.machine();
        let font = match self.start {
            Start::Generic => crate::lfont::own_8x8().fitted(w, h, depth, multi),
            Start::Blank => Font::blank(tr("New character set"), w, h, depth),
            Start::FontFile => {
                let (name, bytes) = self.file.as_ref().ok_or_else(|| tr("Choose a font file first.").to_string())?;
                font_files::read(bytes, name)?.fitted(w, h, depth, multi)
            }
            Start::Memory => {
                let (_, bytes) = self.file.as_ref().ok_or_else(|| tr("Choose a ROM or memory file first.").to_string())?;
                let m = machine.or_else(|| font_map::machine("spectrum")).ok_or_else(|| tr("No machine.").to_string())?;
                let from = bytes.get(self.offset..).unwrap_or(&[]);
                font_map::import(m, 0, from, 1).fitted(w, h, depth, multi)
            }
            Start::Outline => {
                let face = self.faces.get(self.face).ok_or_else(|| tr("There are no fonts to draw from.").to_string())?;
                crate::font_ttf::from_outline(face, w, h, &crate::font_ttf::latin_chars(), 110).fitted(w, h, depth, multi)
            }
        };
        let mut font = font;
        font.multicolour = multi;
        if font.name.is_empty() {
            font.name = tr("New character set").to_string();
        }
        Ok(font)
    }

    pub(super) fn sheet(&self) -> Result<SheetInfo, String> {
        let font = self.font()?;
        let machine = if self.machine_order { self.machine() } else { None };
        let extra = self.count.saturating_sub(font.glyphs.len());
        Ok(SheetInfo::new(font, machine, extra))
    }
}

/// Whether a file's name is a font that opens in Paint as a character set.
pub(super) fn is_font_name(path: &Path) -> bool {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| matches!(e.as_str(), "lfont" | "psf" | "bdf"))
}

/// A page for a character set, or why it can't have one.
pub(super) fn charset_page(info: SheetInfo) -> Result<Page, String> {
    let (w, h) = (info.width(), info.height());
    if w > 4096 || h > 4096 {
        return Err(tf!("The set is {w} \u{D7} {h} pixels as a sheet, too big to paint on."));
    }
    let mut format = Format::custom(w, h, 1usize << info.font.depth);
    if info.font.multicolour {
        format.aspect = 2.0;
    }
    let pixels = info.pixels();
    let mut page = Page::new(format);
    for (i, c) in info.font.palette.iter().enumerate().take(page.palette.len()) {
        page.palette.set(i as u8, *c);
    }
    if let Some(Surface::Indexed(v)) = page.layers.first_mut().map(|l| &mut l.surface) {
        v.copy_from_slice(&pixels);
    }
    page.charset = Some(Box::new(info));
    Ok(page)
}

/// The bytes a set is saved as, by the file's ending, and a note for the person where something was left out.
pub(super) fn font_bytes(info: &SheetInfo, font: &Font, ending: &str) -> Result<Vec<u8>, String> {
    let machine = info.machine.and_then(font_map::machine);
    match ending {
        "lfont" => Ok(font.to_text().into_bytes()),
        "psf" => font_files::psf_bytes(font, if font.width == 8 && matches!(font.glyphs.len(), 256 | 512) { 1 } else { 2 }),
        "bdf" => font_files::bdf_bytes(font),
        "prg" | "64c" => Ok(font_files::prg_bytes(font, machine, 0x3000)),
        "chr" if font.depth == 2 && !font.multicolour => font_files::chr2_bytes(font, machine),
        _ => Ok(font_files::raw_bytes(font, machine, None)),
    }
}

impl Limoniter {
    /// A font file opened in Paint (or brought to the front, if it already is).
    pub(super) fn open_font_page(&mut self, path: &Path) -> bool {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self.docs.iter().position(|d| d.paint.is_some() && d.path.as_deref().is_some_and(|p| same_path(p, &full))) {
            self.active = i;
            return true;
        }
        let read = std::fs::read(&full).map_err(|e| e.to_string()).and_then(|bytes| font_files::read(&bytes, &full.to_string_lossy())).and_then(|font| charset_page(SheetInfo::new(font, None, 0)));
        match read {
            Ok(page) => {
                self.open_paint_page(page, Some(full.clone()));
                self.note_recent_file(&full);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't open {}.\n\n{e}", full.display()));
                false
            }
        }
    }

    /// Saves a character set page as a font file, when the name's ending is one: None for anything else, which is
    /// saved as a picture.
    pub(super) fn paint_write_charset(&mut self, index: usize, path: &Path) -> Option<bool> {
        let tab = self.docs[index].paint.as_deref()?;
        let info = tab.editor.page.charset.as_deref()?;
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !matches!(ending.as_str(), "lfont" | "psf" | "bdf" | "bin" | "ch8" | "fnt" | "udg" | "chr" | "prg" | "64c") {
            return None;
        }
        let font = info.read_back(&tab.editor.page.sheet_pixels()?);
        let result = font_bytes(info, &font, &ending).and_then(|bytes| crate::codec::write_file(path, &bytes).map_err(|e| e.to_string()));
        Some(match result {
            Ok(()) => {
                if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                    tab.editor.mark_saved();
                }
                self.docs[index].path = Some(path.to_path_buf());
                self.note_recent_file(path);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        })
    }

    /// Save As for a character set page: its own files first, then the pictures.
    pub(super) fn paint_save_charset_as(&mut self, index: usize) -> Option<bool> {
        self.docs[index].paint.as_deref()?.editor.page.charset.as_deref()?;
        let stem = self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| tr("Character set").to_string(), |s| s.to_string_lossy().into_owned());
        let mut dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save the character set")).set_file_name(format!("{stem}.lfont"));
        for e in Export::ALL {
            let endings: &[&str] = match e {
                Export::Lfont => &["lfont"],
                Export::Raw => &["bin", "ch8", "udg", "fnt"],
                Export::Prg => &["prg", "64c"],
                Export::Chr2 => &["chr"],
                Export::Psf1 | Export::Psf2 => &["psf"],
                Export::Bdf => &["bdf"],
            };
            if e != Export::Psf2 {
                dialog = dialog.add_filter(tr(e.name()), endings);
            }
        }
        let dialog = dialog.add_filter(tr("PNG picture"), &["png"]).add_filter(tr("OpenRaster picture (keeps layers)"), &["ora"]).add_filter(tr("BMP picture"), &["bmp"]);
        Some(match dialog.save_file() {
            Some(path) => self.paint_write_asking(index, &path, true),
            None => false,
        })
    }

    /// File, New character set: the box.
    pub(super) fn open_new_charset_box(&mut self) {
        self.paint_new_charset = Some(Box::<NewCharsetBox>::default());
    }

    /// A set opened in Paint as a new tab.
    pub(super) fn open_charset_sheet(&mut self, info: SheetInfo) {
        match charset_page(info) {
            Ok(page) => self.open_paint_page(page, None),
            Err(e) => self.message("Limonite Paint", e),
        }
    }

    pub(super) fn paint_new_charset_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_new_charset.take() else { return };
        let mut open = true;
        let mut made = false;
        let mut cancel = false;
        crate::fit::Dialog::new(tr("New character set")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            egui::Grid::new("paint-new-charset").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Machine"));
                let was = b.machine;
                egui::ComboBox::from_id_salt("paint-new-charset-machine").selected_text(b.machine().map_or_else(|| tr("No machine in particular").to_string(), |m| tr(m.name).to_string())).width(320.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut b.machine, None, tr("No machine in particular"));
                    for (i, m) in font_map::machines().iter().enumerate() {
                        ui.selectable_value(&mut b.machine, Some(i), tr(m.name));
                    }
                });
                if b.machine != was
                    && let Some(m) = b.machine()
                {
                    b.size = m.cell;
                    b.count = m.codes().len();
                    b.machine_order = true;
                }
                ui.end_row();
                ui.label(tr("Pixels"));
                egui::ComboBox::from_id_salt("paint-new-charset-kind").selected_text(tr(b.kind.name())).width(320.0).show_ui(ui, |ui| {
                    for k in PixelKind::ALL {
                        if ui.selectable_value(&mut b.kind, k, tr(k.name())).clicked() && k == PixelKind::C64Multi {
                            b.size = (4, 8);
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("Size"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut b.size.0).range(1..=64));
                    ui.label("\u{D7}");
                    ui.add(egui::DragValue::new(&mut b.size.1).range(1..=64));
                    for (w, h) in SIZES {
                        if ui.small_button(format!("{w}\u{D7}{h}")).clicked() {
                            b.size = (w, h);
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("Characters"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut b.count).range(1..=1024));
                    for n in COUNTS {
                        if ui.small_button(n.to_string()).clicked() {
                            b.count = n;
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("Grid order"));
                ui.add_enabled_ui(b.machine.is_some(), |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut b.machine_order, true, tr("The machine's"));
                        ui.selectable_value(&mut b.machine_order, false, tr("The font's own"));
                    });
                });
                ui.end_row();
                ui.label(tr("Start from"));
                egui::ComboBox::from_id_salt("paint-new-charset-start").selected_text(tr(b.start.name())).width(320.0).show_ui(ui, |ui| {
                    for s in Start::ALL {
                        ui.selectable_value(&mut b.start, s, tr(s.name()));
                    }
                });
                ui.end_row();
            });
            match b.start {
                Start::FontFile | Start::Memory => {
                    ui.horizontal(|ui| {
                        if ui.button(tr("Choose file\u{2026}")).clicked()
                            && let Some(path) = crate::sys_dialogs::file_dialog().pick_file()
                        {
                            match std::fs::read(&path) {
                                Ok(bytes) => {
                                    if b.start == Start::Memory {
                                        let m = b.machine().or_else(|| font_map::machine("spectrum"));
                                        b.candidates = m.map(|m| font_map::find_font(m, &bytes[..bytes.len().min(4 << 20)])).unwrap_or_default();
                                        b.offset = b.candidates.first().map_or(0, |c| c.offset);
                                    }
                                    b.file = Some((path.to_string_lossy().into_owned(), bytes));
                                    b.error = None;
                                }
                                Err(e) => b.error = Some(e.to_string()),
                            }
                        }
                        ui.label(b.file.as_ref().map_or_else(|| tr("No file chosen").to_string(), |(n, _)| n.rsplit(['/', '\\']).next().unwrap_or(n).to_string()));
                    });
                    if b.start == Start::Memory && b.file.is_some() {
                        ui.horizontal(|ui| {
                            ui.label(tr("Offset"));
                            let top = b.file.as_ref().map_or(0, |(_, f)| f.len().saturating_sub(1));
                            ui.add(egui::DragValue::new(&mut b.offset).range(0..=top).hexadecimal(4, false, true));
                            if b.candidates.is_empty() {
                                ui.label(tr("No font was found by looking; choose the offset."));
                            }
                            for c in b.candidates.clone().iter().take(6) {
                                if ui.small_button(format!("{:#06X}", c.offset)).clicked() {
                                    b.offset = c.offset;
                                }
                            }
                        });
                        if let Ok(f) = b.font() {
                            draw_sample(ui, &f, "ABC abc 123", 2);
                        }
                    }
                }
                Start::Outline => {
                    egui::ComboBox::from_id_salt("paint-new-charset-face").selected_text(b.faces.get(b.face).map_or_else(String::new, |f| match f {
                        Face::Outline { family, .. } => family.clone(),
                        Face::Bitmap(_) => String::new(),
                    })).width(320.0).show_ui(ui, |ui| {
                        let names: Vec<String> = b.faces.iter().map(|f| if let Face::Outline { family, .. } = f { family.clone() } else { String::new() }).collect();
                        for (i, n) in names.into_iter().enumerate() {
                            ui.selectable_value(&mut b.face, i, n);
                        }
                    });
                    if ui.button(tr("From a font file\u{2026}")).clicked()
                        && let Some(path) = crate::sys_dialogs::file_dialog().add_filter(tr("Fonts"), &["ttf", "otf", "ttc"]).pick_file()
                        && let Ok(bytes) = std::fs::read(&path)
                        && let Some(face) = crate::paint::text::face_from_file(bytes)
                    {
                        b.faces.insert(0, face);
                        b.face = 0;
                    }
                    ui.label(tr("Each letter is drawn at the size of the cell and made pixels."));
                }
                _ => {}
            }
            if let Some(e) = &b.error {
                ui.colored_label(egui::Color32::LIGHT_RED, e);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                made = ui.button(tr("Make")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if made {
            match b.sheet() {
                Ok(info) => {
                    self.open_charset_sheet(info);
                }
                Err(e) => {
                    b.error = Some(e);
                    self.paint_new_charset = Some(b);
                }
            }
        } else if open && !cancel && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.paint_new_charset = Some(b);
        }
    }

    /// The Character set panel, for the Paint tab in front when it shows a set.
    pub(super) fn charset_window(&mut self, ctx: &egui::Context) {
        let active = self.active;
        let Some(tab) = self.docs.get(active).and_then(|d| d.paint.as_deref()) else { return };
        let Some(info) = tab.editor.page.charset.as_deref().cloned() else { return };
        let Some(pixels) = tab.editor.page.sheet_pixels() else { return };
        let selection = tab.editor.selection.as_ref().map(|s| (s.bounds.x0, s.bounds.y0, s.bounds.x1, s.bounds.y1));
        let font = info.read_back(&pixels);
        let mut ui_state = std::mem::take(&mut self.charset_ui);
        let mut op: Option<Op> = None;
        let mut variant: Option<Variant> = None;
        let mut reorder: Option<Option<&'static str>> = None;
        let mut export: Option<(bool, Option<&'static str>)> = None;
        crate::fit::Dialog::new(tr("Character set")).default_pos(egui::pos2(ctx.content_rect().right() - 340.0, 80.0)).default_width(300.0).show(ctx, |ui| {
            ui.label(tf!("{name}: {n} glyphs of {w}\u{D7}{h}, {bits}-bit", name = font.name, n = font.glyphs.len(), w = font.width, h = font.height, bits = font.depth));
            ui.horizontal(|ui| {
                ui.label(tr("Grid order"));
                let now = info.machine.and_then(font_map::machine).map_or_else(|| tr("The font's own").to_string(), |m| tr(m.name).to_string());
                egui::ComboBox::from_id_salt("charset-order").selected_text(now).show_ui(ui, |ui| {
                    if ui.selectable_label(info.machine.is_none(), tr("The font's own")).clicked() {
                        reorder = Some(None);
                    }
                    for m in font_map::machines() {
                        if ui.selectable_label(info.machine == Some(m.id), tr(m.name)).clicked() {
                            reorder = Some(Some(m.id));
                        }
                    }
                });
            });
            ui.separator();
            ui.label(tr("Preview"));
            ui.text_edit_singleline(&mut ui_state.text);
            ui.horizontal(|ui| {
                for s in 1..=3 {
                    ui.selectable_value(&mut ui_state.scale, s, format!("{s}\u{D7}"));
                }
                ui.label(tr("as drawn on"));
                let now = ui_state.show_as.and_then(font_map::machine).map_or_else(|| tr("the font's own").to_string(), |m| tr(m.name).to_string());
                egui::ComboBox::from_id_salt("charset-show-as").selected_text(now).show_ui(ui, |ui| {
                    ui.selectable_value(&mut ui_state.show_as, None, tr("the font's own"));
                    for m in font_map::machines() {
                        ui.selectable_value(&mut ui_state.show_as, Some(m.id), tr(m.name));
                    }
                });
            });
            let shown = ui_state.show_as.and_then(font_map::machine).or_else(|| info.machine.and_then(font_map::machine).filter(|_| false));
            match shown {
                Some(m) => {
                    let c = font_map::compile(&font, m, None);
                    let (codes, missing) = font_map::text_codes(m, &ui_state.text, TextMode::Screen);
                    let glyphs: Vec<Option<&crate::lfont::Glyph>> = codes.iter().map(|code| c.slots.get(code).map(|g| &font.glyphs[*g])).collect();
                    draw_glyphs(ui, &font, &glyphs, ui_state.scale);
                    if !missing.is_empty() {
                        ui.label(tf!("No code on this machine for: {list}", list = missing.iter().collect::<String>()));
                    }
                }
                None => draw_sample(ui, &font, &ui_state.text, ui_state.scale),
            }
            ui.separator();
            ui.label(if selection.is_some() { tr("Change the glyphs selected:") } else { tr("Change every glyph (select some to change only those):") });
            ui.horizontal_wrapped(|ui| {
                for o in Op::ALL {
                    if ui.small_button(tr(o.name())).clicked() {
                        op = Some(o);
                    }
                }
            });
            ui.separator();
            ui.label(tr("Make a variant of the whole set as a new set:"));
            ui.horizontal_wrapped(|ui| {
                for v in Variant::ALL {
                    if ui.small_button(tr(v.word())).clicked() {
                        variant = Some(v);
                    }
                }
            });
            ui.separator();
            ui.label(tr("Compile for a machine"));
            ui.horizontal(|ui| {
                for m in font_map::machines().iter().take(4) {
                    if ui.small_button(tr(m.name)).clicked() {
                        export = Some((false, Some(m.id)));
                    }
                }
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("charset-compile").selected_text(tr("Other machine\u{2026}")).show_ui(ui, |ui| {
                    for m in font_map::machines().iter().skip(4) {
                        if ui.selectable_label(false, tr(m.name)).clicked() {
                            export = Some((false, Some(m.id)));
                        }
                    }
                });
                if ui.button(tr("Save source\u{2026}")).on_hover_text(tr("The glyphs as source code, in the order of the machine chosen above or the font's own")).clicked() {
                    export = Some((true, ui_state.show_as));
                }
                egui::ComboBox::from_id_salt("charset-form").selected_text(tr(ui_state.form.name())).show_ui(ui, |ui| {
                    for f in crate::table_gen::Form::ALL {
                        ui.selectable_value(&mut ui_state.form, f, tr(f.name()));
                    }
                });
            });
            for line in &ui_state.report {
                ui.label(line);
            }
        });
        self.charset_ui = ui_state;
        // What was chosen.
        if let Some(op) = op {
            let cells = match selection {
                Some(r) => info.cells_in(r),
                None => (0..info.cells.len()).collect(),
            };
            let mut p = pixels;
            if !info.apply(&mut p, &cells, op) {
                self.message("Limonite Paint", tr("Only a square glyph can be turned.").to_string());
            } else if let Some(tab) = self.docs[active].paint.as_deref_mut()
                && tab.editor.page.set_sheet_pixels(op.name(), &p)
            {
                tab.editor.page_changed();
            }
        }
        if let Some(v) = variant {
            let made = font.variant(v);
            self.open_charset_sheet(SheetInfo::new(made, None, 0));
        }
        if let Some(to) = reorder {
            self.open_charset_sheet(SheetInfo::new(font.clone(), to.and_then(font_map::machine), 0));
        }
        if let Some((as_source, machine)) = export {
            self.charset_export(&info, &font, as_source, machine.and_then(font_map::machine));
        }
    }

    /// Compiles the set for a machine and saves it (raw bytes or source), with the report of where each glyph went.
    fn charset_export(&mut self, info: &SheetInfo, font: &Font, as_source: bool, machine: Option<&'static Machine>) {
        let label = crate::quantise::identifier(&font.name.to_lowercase());
        let form = self.charset_ui.form;
        if let Some(m) = machine {
            let c = font_map::compile(font, m, None);
            self.charset_ui.report = c.report.lines(m);
        } else {
            self.charset_ui.report.clear();
        }
        let machine = machine.or_else(|| info.machine.and_then(font_map::machine).filter(|_| as_source));
        let (title, ending) = if as_source { (tr("Save the character set as source"), "asm") } else { (tr("Compile the character set"), "bin") };
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(title).set_file_name(format!("{label}.{ending}")).save_file() else { return };
        let result = if as_source { Ok(font_files::source(font, machine, &label, form).into_bytes()) } else { Ok::<_, String>(font_files::raw_bytes(font, machine, None)) };
        match result.and_then(|bytes| crate::codec::write_file(&path, &bytes).map_err(|e| e.to_string())) {
            Ok(()) => {}
            Err(e) => self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{e}", path.display())),
        }
    }
}

/// Text drawn with the font's own glyphs, in white on dark.
fn draw_sample(ui: &mut egui::Ui, font: &Font, text: &str, scale: usize) {
    let glyphs: Vec<Option<&crate::lfont::Glyph>> = text.chars().map(|c| font.find_char(c)).collect();
    draw_glyphs(ui, font, &glyphs, scale);
}

fn draw_glyphs(ui: &mut egui::Ui, font: &Font, glyphs: &[Option<&crate::lfont::Glyph>], scale: usize) {
    let px = scale as f32 * if font.multicolour { 2.0 } else { 1.0 };
    let per_line = ((ui.available_width() / (font.width as f32 * px)).floor() as usize).max(1);
    let lines = glyphs.len().div_ceil(per_line).max(1);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(per_line as f32 * font.width as f32 * px, lines as f32 * (font.height as f32 * scale as f32 + 2.0)), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(16, 16, 32));
    let pen = |v: u8| match v {
        0 => egui::Color32::TRANSPARENT,
        1 => egui::Color32::WHITE,
        2 => egui::Color32::from_rgb(255, 120, 120),
        3 => egui::Color32::from_rgb(120, 200, 255),
        n => egui::Color32::from_gray(80 + n.min(15) * 11),
    };
    for (i, g) in glyphs.iter().enumerate() {
        let Some(g) = g else { continue };
        let (ox, oy) = ((i % per_line) as f32 * font.width as f32 * px, (i / per_line) as f32 * (font.height as f32 * scale as f32 + 2.0));
        for y in 0..font.height {
            for x in 0..font.width {
                let v = g.pixels[y * font.width + x];
                if v != 0 {
                    let p = rect.min + egui::vec2(ox + x as f32 * px, oy + y as f32 * scale as f32);
                    painter.rect_filled(egui::Rect::from_min_size(p, egui::vec2(px, scale as f32)), 0.0, pen(v));
                }
            }
        }
    }
}

impl PaintTab {
    /// Whether this tab shows a character set.
    pub(super) fn is_charset(&self) -> bool {
        self.editor.page.charset.is_some()
    }
}


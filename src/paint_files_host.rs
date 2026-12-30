//! Paint's two small file boxes: the options of a JPEG (its quality) or a WebP (lossless or lossy) before the
//! picture is saved, and File, Export, Raw image data, which turns the picture into bit planes or chunky pixels
//! (`paint::raw`) and shows how big they come out before saving them as a binary file or as source.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::page::{Page, Rect as PRect};
use crate::paint::raw::{self, Exported, Layout, MaskAt, MaskFrom, Options, Output, Padding, PaletteForm};

/// Which box it is, and what it has chosen so far.
enum Kind {
    /// Before saving a JPEG (with a quality) or a WebP (lossless, or lossy with a quality).
    Options { path: PathBuf, jpeg: bool, quality: u8, webp: crate::webp_lossy::Choice, transparent: bool },
    Raw(Box<RawState>),
    /// File, Export, Icon set.
    Icons(Box<paint_iconset_host::IconState>),
    /// The boxes of Paint's other files (icons, sprites, SVG, PDF, disk images).
    More(Box<paint_more_files_host::MoreState>),
}

/// What the Raw image data box has chosen. Anything typed that doesn't make sense waits to be corrected.
pub(super) struct RawState {
    pub(super) layout: Layout,
    /// Empty for as many planes as the palette needs.
    pub(super) planes: Option<usize>,
    pub(super) padding: Padding,
    pub(super) bits: u8,
    pub(super) mask: bool,
    /// Take the mask from every pixel but this palette colour, rather than from where the layers are solid.
    pub(super) mask_colour: bool,
    pub(super) mask_at: MaskAt,
    /// The mask goes before the data (or before each row's planes), and is set where the picture is see-through, and the
    /// index see-through pixels take.
    pub(super) mask_before: bool,
    pub(super) mask_inverted: bool,
    pub(super) clear_as: u8,
    pub(super) palette: PaletteForm,
    pub(super) output: Output,
    pub(super) label: String,
    /// Only a rectangle: its left, top, width and height as typed.
    pub(super) part: bool,
    /// The brush in hand is the picture to make, as a page of its own (None when there is no brush).
    pub(super) brush: Option<Page>,
    pub(super) use_brush: bool,
    pub(super) rect: [String; 4],
    /// The planes the palette needs, and the transparent colour if there is one.
    needed: usize,
    transparent: Option<u8>,
    /// The layouts the picture can be put in, and whether it's HAM, which has as many planes as it has.
    layouts: &'static [Layout],
    ham: bool,
    /// The options last worked out, and what they made.
    last: Option<(Options, Result<Exported, String>)>,
    /// Whether `last` was made from the brush.
    last_brush: bool,
}

pub(super) struct FileBox {
    index: usize,
    kind: Kind,
}

impl RawState {
    pub(super) fn new(page: &Page) -> RawState {
        let likely = raw::likely(page);
        RawState {
            layout: likely.layout,
            planes: None,
            padding: likely.padding,
            bits: likely.bits,
            mask: false,
            mask_colour: false,
            mask_at: MaskAt::After,
            mask_before: false,
            mask_inverted: false,
            clear_as: 0,
            palette: likely.palette,
            output: Output::Binary,
            label: "picture".into(),
            part: false,
            brush: None,
            use_brush: false,
            rect: ["0".into(), "0".into(), page.width.to_string(), page.height.to_string()],
            needed: raw::default_planes(page),
            transparent: page.palette.transparent.filter(|_| page.is_indexed() && !page.is_ham()),
            layouts: Layout::of(page),
            ham: page.is_ham(),
            last: None,
            last_brush: false,
        }
    }

    /// The choices as `raw`'s options. A rectangle that isn't four whole numbers is an error to show.
    pub(super) fn options(&self) -> Result<Options, String> {
        let rect = if self.part && !self.use_brush {
            let n: Vec<Option<i32>> = self.rect.iter().map(|t| t.trim().parse::<i32>().ok()).collect();
            match n[..] {
                [Some(x), Some(y), Some(w), Some(h)] if x >= 0 && y >= 0 && w > 0 && h > 0 => Some(PRect::new(x, y, x + w, y + h)),
                _ => return Err(tr("The rectangle needs its left, top, width and height as whole numbers, the width and height more than 0.").to_string()),
            }
        } else {
            None
        };
        let mask = match (self.mask, self.mask_colour, self.transparent) {
            (false, _, _) => None,
            (true, true, Some(t)) => Some(MaskFrom::Transparent(t)),
            (true, _, _) => Some(MaskFrom::Layers),
        };
        Ok(Options { layout: self.layout, planes: self.planes, padding: self.padding, bits: self.bits, mask, mask_at: self.mask_at, mask_before: self.mask_before, mask_inverted: self.mask_inverted, clear_as: self.clear_as, palette: self.palette, output: self.output, label: self.label.clone(), rect })
    }

    /// What the choices make of the page, worked out again only when they change.
    pub(super) fn exported(&mut self, page: &Page) -> Result<Exported, String> {
        let options = self.options()?;
        if let Some((o, r)) = &self.last
            && *o == options
            && self.last_brush == self.use_brush
        {
            return r.clone();
        }
        let result = match (&self.brush, self.use_brush) {
            (Some(brush), true) => raw::export(brush, &options),
            _ => raw::export(page, &options),
        };
        self.last = Some((options, result.clone()));
        self.last_brush = self.use_brush;
        result
    }
}

impl FileBox {
    pub(super) fn options(index: usize, path: PathBuf, jpeg: bool, quality: u8, webp: crate::webp_lossy::Choice, transparent: bool) -> FileBox {
        FileBox { index, kind: Kind::Options { path, jpeg, quality, webp, transparent } }
    }

    pub(super) fn icons(index: usize, page: &Page, stem: &str) -> FileBox {
        FileBox { index, kind: Kind::Icons(Box::new(paint_iconset_host::IconState::new(page, stem))) }
    }

    #[cfg(test)]
    pub(super) fn icon_state(&mut self) -> Option<&mut paint_iconset_host::IconState> {
        match &mut self.kind {
            Kind::Icons(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn more(index: usize, state: paint_more_files_host::MoreState) -> FileBox {
        FileBox { index, kind: Kind::More(Box::new(state)) }
    }

    pub(super) fn index(&self) -> usize {
        self.index
    }

    pub(super) fn more_mut(&mut self) -> Option<&mut paint_more_files_host::MoreState> {
        match &mut self.kind {
            Kind::More(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn raw(index: usize, page: &Page) -> FileBox {
        FileBox { index, kind: Kind::Raw(Box::new(RawState::new(page))) }
    }

    /// The same box with the brush in hand on offer as a part of the picture.
    pub(super) fn with_brush(mut self, brush: Option<Page>) -> FileBox {
        if let Kind::Raw(r) = &mut self.kind {
            r.brush = brush;
        }
        self
    }

    #[cfg(test)]
    pub(super) fn raw_state(&mut self) -> Option<&mut RawState> {
        match &mut self.kind {
            Kind::Raw(r) => Some(r),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn quality(&mut self) -> Option<&mut u8> {
        match &mut self.kind {
            Kind::Options { quality, .. } => Some(quality),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn webp_choice(&mut self) -> Option<&mut crate::webp_lossy::Choice> {
        match &mut self.kind {
            Kind::Options { webp, jpeg: false, .. } => Some(webp),
            _ => None,
        }
    }
}

fn layout_name(l: Layout) -> &'static str {
    match l {
        Layout::Interleaved => tr("Interleaved bit planes"),
        Layout::Consecutive => tr("Consecutive bit planes"),
        Layout::Chunky => tr("Chunky pixels"),
        Layout::AtariSt => tr("Atari ST word-interleaved planes"),
        Layout::PackLut => tr("PackLut (AAA): two pens to 4x4 pixels"),
        Layout::Words => tr("16-bit pixels (AAA)"),
        Layout::Guns => tr("24-bit, planes of bytes: blue, green, red (AAA)"),
        Layout::PackHy => tr("PackHy (AAA): two 24-bit colours to 4x4 pixels"),
    }
}

fn padding_name(p: Padding) -> &'static str {
    match p {
        Padding::Byte => tr("None (to a byte)"),
        Padding::Word => tr("16 bits (a word)"),
        Padding::Long => tr("32 bits (AGA fetch)"),
        Padding::Quad => tr("64 bits (AGA fetch)"),
    }
}

fn palette_name(p: PaletteForm) -> &'static str {
    match p {
        PaletteForm::None => tr("No palette"),
        PaletteForm::Amiga12 => tr("$0RGB words (4 bits a level)"),
        PaletteForm::Aga24 => tr("AGA 24-bit (two words a colour)"),
        PaletteForm::Long => tr("AAA 24-bit (a longword a colour)"),
        PaletteForm::Rgb => tr("Red, green and blue bytes"),
    }
}

/// What the person did in a frame of the box.
enum Reply {
    Stay,
    Close,
    /// Save with the options (JPEG's or WebP's) chosen.
    SaveOptions,
    /// Save the raw data to a file of the person's choosing.
    SaveRaw,
    /// Put the raw source in a new tab.
    SourceTab,
    /// What one of the other files' boxes asked (see `paint_more_files_host`).
    More(paint_more_files_host::MoreReply),
}

fn options_ui(ui: &mut egui::Ui, jpeg: bool, quality: &mut u8, webp: &mut crate::webp_lossy::Choice, transparent: bool) -> Reply {
    let mut reply = Reply::Stay;
    if jpeg {
        ui.label(tr("A JPEG is smaller the lower its quality, but loses fine detail."));
        let mut q = i32::from(*quality);
        ui.add(egui::Slider::new(&mut q, 1..=100).text(tr("Quality")));
        *quality = q as u8;
        if transparent {
            ui.label(tr("A JPEG can't be see-through: the see-through parts will take the background colour."));
        }
    } else {
        super::assets_host::webp_choice_ui(ui, webp);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Save")).clicked() {
            reply = Reply::SaveOptions;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Close;
        }
    });
    reply
}

fn choose<T: Copy + PartialEq>(ui: &mut egui::Ui, id: &str, current: &mut T, all: &[T], name: impl Fn(T) -> &'static str) {
    egui::ComboBox::from_id_salt(id).selected_text(name(*current)).show_ui(ui, |ui| {
        for &v in all {
            ui.selectable_value(current, v, name(v));
        }
    });
}

fn raw_ui(ui: &mut egui::Ui, r: &mut RawState, page: &Page) -> (Reply, Option<Exported>) {
    let mut reply = Reply::Stay;
    egui::Grid::new("paint-raw-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Layout"));
        choose(ui, "paint-raw-layout", &mut r.layout, r.layouts, layout_name);
        ui.end_row();
        let chunky = r.layout == Layout::Chunky;
        if chunky {
            ui.label(tr("Bits a pixel"));
            egui::ComboBox::from_id_salt("paint-raw-bits").selected_text(r.bits.to_string()).show_ui(ui, |ui| {
                for b in [8u8, 4, 2, 1] {
                    ui.selectable_value(&mut r.bits, b, b.to_string());
                }
            });
            ui.end_row();
        } else if !r.ham && matches!(r.layout, Layout::Interleaved | Layout::Consecutive | Layout::AtariSt) {
            ui.label(tr("Planes"));
            let text = r.planes.map_or_else(|| tf!("As the palette needs ({n})", n = r.needed), |p| p.to_string());
            egui::ComboBox::from_id_salt("paint-raw-planes").selected_text(text).show_ui(ui, |ui| {
                let auto = tf!("As the palette needs ({n})", n = r.needed);
                ui.selectable_value(&mut r.planes, None, auto);
                for p in 1..=8usize {
                    ui.selectable_value(&mut r.planes, Some(p), p.to_string());
                }
            });
            ui.end_row();
        }
        ui.label(tr("Pad each row to"));
        choose(ui, "paint-raw-pad", &mut r.padding, &Padding::ALL, padding_name);
        ui.end_row();
        ui.label(tr("Mask plane"));
        ui.horizontal(|ui| {
            ui.checkbox(&mut r.mask, tr("Add one"));
            if r.mask {
                if r.transparent.is_some() {
                    ui.selectable_value(&mut r.mask_colour, false, tr("where the layers are solid"));
                    ui.selectable_value(&mut r.mask_colour, true, tr("all but the transparent colour"));
                }
                if r.layout == Layout::Interleaved {
                    ui.selectable_value(&mut r.mask_at, MaskAt::After, tr("after the planes"));
                    ui.selectable_value(&mut r.mask_at, MaskAt::Interleaved, tr("row by row, as a blitter object"));
                }
            }
        });
        ui.end_row();
        if r.mask {
            ui.label(tr("Mask goes"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut r.mask_before, false, tr("after the data"));
                ui.selectable_value(&mut r.mask_before, true, tr("before the data"));
                ui.checkbox(&mut r.mask_inverted, tr("Inverted")).on_hover_text(tr("Set where the picture is see-through, for machines that AND with the opposite sense"));
            });
            ui.end_row();
            if !r.mask_colour && !r.ham && r.layouts.contains(&Layout::Chunky) {
                ui.label(tr("See-through pixels are colour"));
                ui.add(egui::DragValue::new(&mut r.clear_as).range(0..=255));
                ui.end_row();
            }
        }
        if !r.layout.direct() {
            ui.label(tr("Palette"));
            choose(ui, "paint-raw-palette", &mut r.palette, &[PaletteForm::None, PaletteForm::Amiga12, PaletteForm::Aga24, PaletteForm::Long, PaletteForm::Rgb], palette_name);
            ui.end_row();
        }
        ui.label(tr("Save as"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut r.output, Output::Binary, tr("A binary file"));
            ui.selectable_value(&mut r.output, Output::Source, tr("Assembler source"));
        });
        ui.end_row();
        if r.output == Output::Source {
            ui.label(tr("Label"));
            ui.add(egui::TextEdit::singleline(&mut r.label).desired_width(160.0));
            ui.end_row();
        }
        ui.label(tr("Part of the picture"));
        ui.horizontal(|ui| {
            if ui.selectable_label(!r.part && !r.use_brush, tr("All of it")).clicked() {
                (r.part, r.use_brush) = (false, false);
            }
            if ui.selectable_label(r.part && !r.use_brush, tr("A rectangle")).clicked() {
                (r.part, r.use_brush) = (true, false);
            }
            if r.brush.is_some() && ui.selectable_label(r.use_brush, tr("The brush")).clicked() {
                (r.part, r.use_brush) = (false, true);
            }
        });
        ui.end_row();
        if r.part && !r.use_brush {
            ui.label(tr("Left, top, width, height"));
            ui.horizontal(|ui| {
                for t in &mut r.rect {
                    ui.add(egui::TextEdit::singleline(t).desired_width(52.0));
                }
            });
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    let exported = r.exported(page);
    match &exported {
        Ok(e) => {
            let (w, h, planes) = (e.width, e.height, e.planes);
            let what = match r.layout {
                Layout::PackLut | Layout::PackHy => tf!("{w} by {h} pixels, packed"),
                Layout::Chunky | Layout::Words | Layout::Guns => tf!("{w} by {h} pixels of {planes} bits each"),
                _ => tf!("{w} by {h} pixels in {planes} planes"),
            };
            ui.label(what);
            let (row, plane, all) = (e.row_bytes, e.plane_bytes, e.data.len());
            ui.label(tf!("{all} bytes of picture: {row} bytes a row, {plane} bytes a plane"));
            if let Some((changed, blocks)) = e.blocks {
                ui.label(if changed == 0 { tr("No block of 4x4 pixels has more than two colours, so nothing is lost.").to_string() } else { tf!("{changed} of the {blocks} blocks of 4x4 pixels have more than two colours, and get the nearest two.") });
            }
            if e.mask_bytes > 0 {
                let mask = e.mask_bytes;
                ui.label(tf!("{mask} bytes of them are the mask plane"));
            }
            if !e.palette.is_empty() {
                let colours = e.palette.len();
                ui.label(tf!("{colours} bytes of palette"));
            }
        }
        Err(msg) => {
            ui.colored_label(ui.visuals().error_fg_color, msg.as_str());
        }
    }
    ui.add_space(6.0);
    let ok = exported.is_ok();
    ui.horizontal(|ui| {
        if ui.add_enabled(ok, egui::Button::new(tr("Save\u{2026}"))).clicked() {
            reply = Reply::SaveRaw;
        }
        if r.output == Output::Source && ui.add_enabled(ok, egui::Button::new(tr("Show in a new tab"))).clicked() {
            reply = Reply::SourceTab;
        }
        if ui.button(tr("Close")).clicked() {
            reply = Reply::Close;
        }
    });
    (reply, exported.ok())
}

impl Limoniter {
    pub(super) fn paint_file_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_box.take() else { return };
        let index = b.index;
        if self.docs.get(index).and_then(|d| d.paint.as_deref()).is_none() {
            return;
        }
        let title = match &b.kind {
            Kind::Options { jpeg: true, .. } => tr("Save as JPEG"),
            Kind::Options { .. } => tr("Save as WebP"),
            Kind::Raw(_) => tr("Export raw image data"),
            Kind::Icons(_) => tr("Export icon set"),
            Kind::More(s) => Self::paint_more_title(s),
        };
        let mut open = true;
        let mut reply = Reply::Stay;
        let mut made: Option<Exported> = None;
        let Some(tab) = self.docs[index].paint.as_deref() else { return };
        let page = &tab.editor.page;
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| match &mut b.kind {
            Kind::Options { jpeg, quality, webp, transparent, .. } => reply = options_ui(ui, *jpeg, quality, webp, *transparent),
            Kind::Raw(r) => (reply, made) = raw_ui(ui, r, page),
            Kind::Icons(s) => {
                if paint_iconset_host::icons_ui(ui, s, page) {
                    reply = Reply::Close;
                }
            }
            Kind::More(s) => reply = Reply::More(paint_more_files_host::more_ui(ui, s, page)),
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if let Reply::More(r) = reply {
            // Closing the window, or Escape, is Cancel.
            let r = if matches!(r, paint_more_files_host::MoreReply::Stay) && (!open || escape) { paint_more_files_host::MoreReply::Close } else { r };
            self.paint_more_reply(b, r);
            return;
        }
        match reply {
            Reply::Stay if open && !escape => {
                self.paint_box = Some(b);
            }
            Reply::Stay | Reply::Close => {}
            Reply::SaveOptions => {
                if let Kind::Options { path, jpeg, quality, webp, .. } = b.kind {
                    if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                        if jpeg {
                            tab.jpeg_quality = quality;
                        } else {
                            tab.webp = Some(webp);
                        }
                        tab.options_asked = true;
                    }
                    if !jpeg {
                        self.assets.webp = webp;
                    }
                    self.paint_write(index, &path);
                }
            }
            Reply::SaveRaw => {
                if let (Some(e), Kind::Raw(r)) = (made, &b.kind) {
                    let ending = if r.output == Output::Source { "s" } else { "bin" };
                    let stem = self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| "picture".to_string(), |s| s.to_string_lossy().into_owned());
                    let dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save raw image data")).set_file_name(format!("{stem}.{ending}"));
                    if let Some(path) = dialog.save_file() {
                        match crate::codec::write_file(&path, &e.file()) {
                            Ok(()) => {}
                            Err(err) => {
                                self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{err}", path.display()));
                                self.paint_box = Some(b);
                            }
                        }
                    } else {
                        self.paint_box = Some(b);
                    }
                }
            }
            Reply::More(_) => {}
            Reply::SourceTab => {
                if let Some(text) = made.and_then(|e| e.source) {
                    self.new_document();
                    self.doc().text.set_content(text.lines().map(str::to_string).collect());
                }
            }
        }
    }
}

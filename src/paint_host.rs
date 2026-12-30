//! Limonite Paint in a tab of its own, as the image browser and Clambers are: how a picture opens, saves and closes,
//! the keys that go to it while it is in front (its own win over the editor's), its menus in the bar, and its Prefs.
//! What the tab looks like is `paint_screen`; the New picture box is `paint_new_host`; the picture and its tools are
//! `paint::editor`.

use super::paint_screen::PaintTab;
use super::*;
use crate::paint::brush::PaintMode;
use crate::paint::cell_files;
use crate::paint::editor::{self, Ask, BrushOp, Editor};
use crate::paint::files;
use crate::paint::format::{Clash, Format};
use crate::paint::page::Page;

/// Paint's switches, kept with the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PaintPrefs {
    /// The pointer's place in the Title Bar.
    pub(super) coords: bool,
    /// Round shapes look round on pixels that aren't square.
    pub(super) be_square: bool,
    /// Coordinates count from the top left rather than the bottom left.
    pub(super) origin_ul: bool,
    /// An ellipse is turned by moving the mouse after its size is set, and a click sets it, as in Deluxe Paint.
    pub(super) turn_ellipse: bool,
    /// What opening a picture does while a Paint picture is in front.
    pub(super) on_open: super::paint_import::OnOpen,
    /// What opening a HAM picture does: ask, keep it HAM, or open its colours as true colour.
    pub(super) ham_open: super::paint_ham_host::HamOpen,
    /// What a stroke does to a cell that would have too many colours, as a new picture of each machine group starts
    /// (the Spectrum's, the C64's, the MSX's).
    pub(super) clash: [Clash; 3],
    /// Whether drawing gives the cells it touches its colours, for each of those groups (off is the attribute lock).
    pub(super) colour_cells: [bool; 3],
    /// A tile map's tile grid, and every other tile shaded, over the map.
    pub(super) tile_grid: bool,
    pub(super) tile_shade: bool,
}

/// The machine groups with cells that keep a clash policy of their own, with the setting each is kept in.
const CLASH_GROUPS: [(&str, &str); 3] = [("ZX Spectrum", "paint_clash_zx"), ("Commodore 64", "paint_clash_c64"), ("MSX, BBC Micro, Atari 8-bit", "paint_clash_msx")];

/// The settings that keep each group's attribute lock.
const COLOUR_CELLS: [&str; 3] = ["paint_colour_cells_zx", "paint_colour_cells_c64", "paint_colour_cells_msx"];

/// Which of the clash defaults a format uses, if it has cells.
pub(super) fn clash_group(f: &Format) -> Option<usize> {
    f.cells?;
    CLASH_GROUPS.iter().position(|(g, _)| *g == f.group)
}

impl Default for PaintPrefs {
    fn default() -> Self {
        PaintPrefs { coords: true, be_square: true, origin_ul: false, turn_ellipse: false, on_open: super::paint_import::OnOpen::Ask, ham_open: super::paint_ham_host::HamOpen::Ask, clash: [Clash::Recolour; 3], colour_cells: [true; 3], tile_grid: false, tile_shade: false }
    }
}

impl PaintPrefs {
    pub(super) fn from_settings(settings: &str) -> PaintPrefs {
        let get = |name: &str, default: bool| list_setting(settings, name).first().map_or(default, |v| v == "1");
        let d = PaintPrefs::default();
        let clash = |i: usize| list_setting(settings, CLASH_GROUPS[i].1).first().map_or(d.clash[i], |v| Clash::from_code(v));
        let colour = |i: usize| get(COLOUR_CELLS[i], true);
        PaintPrefs { tile_grid: get("paint_tile_grid", d.tile_grid), tile_shade: get("paint_tile_shade", d.tile_shade), clash: [clash(0), clash(1), clash(2)], colour_cells: [colour(0), colour(1), colour(2)], coords: get("paint_coords", d.coords), be_square: get("paint_square", d.be_square), origin_ul: get("paint_origin_ul", d.origin_ul), turn_ellipse: get("paint_turn_ellipse", d.turn_ellipse), on_open: list_setting(settings, "paint_on_open").first().map_or(d.on_open, |v| super::paint_import::OnOpen::from_code(v)), ham_open: list_setting(settings, "paint_ham_open").first().map_or(d.ham_open, |v| super::paint_ham_host::HamOpen::from_code(v)) }
    }

    pub(super) fn to_settings(self) -> String {
        let mut clash: String = CLASH_GROUPS.iter().zip(self.clash).map(|((_, key), c)| format!("{key}={}\n", c.code())).collect();
        clash.extend(COLOUR_CELLS.iter().zip(self.colour_cells).map(|(key, on)| format!("{key}={}\n", u8::from(on))));
        clash.push_str(&format!("paint_tile_grid={}\npaint_tile_shade={}\n", u8::from(self.tile_grid), u8::from(self.tile_shade)));
        format!("paint_coords={}\npaint_square={}\npaint_origin_ul={}\npaint_turn_ellipse={}\npaint_on_open={}\npaint_ham_open={}\n{clash}", u8::from(self.coords), u8::from(self.be_square), u8::from(self.origin_ul), u8::from(self.turn_ellipse), self.on_open.code(), self.ham_open.code())
    }
}

/// What the Layer menu and the Layers panel ask of a layer's bitplanes. They work on the plane being drawn on, or on
/// plane 0 when none is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PlaneAct {
    /// Edit the layer one bitplane at a time.
    Edit,
    /// Back to painting with the palette.
    Back,
    /// Show only this plane, in black and white.
    ShowAlone,
    /// Show the colours again, with every plane on.
    ShowColours,
    Clear,
    Invert,
    /// Opens the box that asks which plane to copy this one to.
    CopyTo,
    /// Opens the box that asks which two planes to swap.
    Swap,
}

/// What Paint's menus and the command box ask for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PaintAct {
    Plane(PlaneAct),
    /// The New picture box.
    New,
    /// File, New tile map: the box, then a tile map opened as a picture.
    NewTileMap,
    NewCharset,
    /// File, New, LimAmp skin: LimAmp's own skin as a skin to paint (see `paint_skin_host`).
    NewSkin,
    /// The same, starting from the skin LimAmp is using.
    NewSkinFromUse,
    /// File, Put back into the tags: the picture of a sound file's tags this tab is joined to goes back there.
    PutBackTags,
    /// File, Export, Tile map source: a tile map's Export box.
    ExportTiles,
    /// File, Convert to: the New picture box, then the convert box, making a new picture of the format chosen from this one.
    ConvertTo,
    /// File, Export, Raw image data: the box that makes bit planes or chunky pixels of the picture.
    ExportRaw,
    /// File, Export, Icon set: the favicon files, a Windows icon and a macOS icon made from the picture.
    ExportIcons,
    /// File, Export, Machine file: a cell machine's picture saved as that machine's own file.
    ExportMachine,
    /// File, Export, Amiga sprites: a picture of up to 16 colours cut into hardware sprites.
    ExportSprites,
    /// File, Export, SHAM picture: a HAM6 picture as sliced HAM.
    ExportSham,
    /// File, Export, SVG picture.
    ExportSvg,
    /// File, Export, PDF.
    ExportPdf,
    /// File, Save into a disk image: the picture as an IFF file inside an Amiga disk (.adf).
    SaveIntoDisk,
    /// The picture of the file in front, opened in Paint.
    OpenThis,
    Clear,
    NewLayer,
    DuplicateLayer,
    DeleteLayer,
    MergeDown,
    MergeVisible,
    Flatten,
    HideOthers,
    ShowAll,
    ToggleLayers,
    ToggleHistory,
    ToggleToolbox,
    ShowPage,
    Coords,
    BeSquare,
    /// Picture, Reduce colours.
    Reduce,
    /// Picture, Increase colours.
    Increase,
    /// Picture, Crop to selection.
    CropSelection,
    /// Picture, Crop to the picture: its edges of the background colour (or of nothing) trimmed.
    CropPicture,
    /// Picture, Resize.
    Resize,
    /// Picture, Canvas size.
    CanvasSize,
    /// Picture, Effects (Ctrl+E).
    Effects,
    /// Picture, Remove stray pixels.
    StrayPixels,
    /// Picture, Shared palette: one palette for two or more pictures.
    SharedPalette,
    /// Palette, Palettes: the library of machines' and pixel artists' palettes.
    Palettes,
    /// Palette, Load palette file: a palette file's colours fitted to the machine (`paint_palfile_host`).
    LoadPalette,
    /// Palette, Save palette: the picture's palette as a `.gpl`, `.pal`, `.act`, `.hex`, `.ase` or source file.
    SavePalette,
    /// Palette, Adjust these colours: the colours chosen in the palette (or all of them) turned together.
    AdjustColours,
    /// Palette, Dither on and off, invert, and the Dither box.
    DitherOn,
    DitherInvert,
    DitherBox,
    /// Palette, Fill Type.
    FillType,
    /// Prefs: what opening a picture does while a Paint picture is in front.
    OnOpen(super::paint_import::OnOpen),
    OriginUl,
    TurnEllipse,
    ChooseFont,
    Grid,
    ShowGrid,
    GridSettings,
    Symmetry,
    SymmetrySettings,
    /// View: the cells' edges on the page, and the cells a stroke would recolour outlined.
    CellGrid,
    /// View: each cell shown as its two colours only.
    AttrsOnly,
    /// Mode: paint a cell's colours directly, or put that tool down again.
    CellTool,
    /// View and the Layers panel: the cells' colours shown, or hidden so that the raw bitmap shows.
    CellColours,
    /// Picture: every bit of the selection's cells turned over.
    InvertCells,
    /// Picture: the selection's cells' INK and PAPER changed round, keeping the look.
    SwapCells,
    /// Picture: every cell's colours put in number order, once.
    NormaliseCells,
    /// Mode: edit a HAM picture's values (true), or its colours again (false).
    HamValues(bool),
    /// Picture, Re-encode HAM.
    HamReencode,
    /// Prefs: what opening a HAM picture does.
    HamOpen(super::paint_ham_host::HamOpen),
    /// Mode: what a stroke does to a cell that would have too many colours (kept for the picture and as the default).
    SetClash(Clash),
    /// The Spectrum screen designer's cell commands (`paint_zx_host`).
    Cells(super::paint_zx_host::CellAct),
    /// The Spectrum Next Layer 2 painter's files, palette and modes (`paint_next_host`).
    Next(super::paint_next_host::NextAct),
    /// Mode: a CGA composite picture's artifact colour, 0 to 15.
    SetArtifact(u8),
    /// Mode: Matte, Color or Replace (F1, F2, F3).
    SetMode(PaintMode),
    /// An operation of the Brush menu.
    Brush(BrushOp),
    /// Prefs: a brush's corners say what is see-through when they are all one colour.
    AutoTransp,
    SpacingBox,
    AirbrushBox,
    BendBox,
    LoadBrush,
    SaveBrush,
    SaveBrushPng,
    /// Edit: Cut, Copy and Paste go through the brush and the system clipboard.
    Cut,
    Copy,
    Paste,
    /// Edit: the clipboard's picture placed as a new layer, held in Free transform.
    PasteAsLayer,
    /// Layer: a picture file placed on the page in Free transform; with a selection, inside it or filling it.
    PlacePicture,
    PlacePictureFill,
    /// View: the Reference picture box; and turning the reference picture off and on.
    ReferencePicture,
    ReferenceToggle,
    SelectAll,
    Deselect,
    InvertSelection,
    ClearSelection,
    FreeTransform,
    /// Layer, Mask: the current layer's mask.
    Mask(super::paint_masksel_host::MaskAct),
    /// Edit: the selection commands of `paint_masksel_host`.
    Select(super::paint_masksel_host::SelectAct),
}

impl PaintAct {
    pub(super) fn works_without_file(self) -> bool {
        matches!(self, PaintAct::New | PaintAct::NewTileMap | PaintAct::NewCharset | PaintAct::NewSkin | PaintAct::NewSkinFromUse | PaintAct::SharedPalette | PaintAct::Palettes)
    }
}

/// How many pictures Recent remembers.
pub(super) const MOST_RECENT_PICTURES: usize = 6;

impl Limoniter {
    /// Whether a Paint tab is the one in front.
    pub(super) fn paint_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.paint.is_some())
    }

    pub(super) fn paint_tab(&mut self) -> Option<&mut PaintTab> {
        self.docs.get_mut(self.active).and_then(|d| d.paint.as_deref_mut())
    }

    /// Opens a picture in a tab of its own.
    pub(super) fn open_paint_page(&mut self, mut page: Page, path: Option<PathBuf>) {
        page.keep_cell_colours = clash_group(&page.format).is_some_and(|i| !self.paint_prefs.colour_cells[i]);
        if self.no_file() {
            self.docs.clear();
        }
        let n = self.docs.iter().filter(|d| d.paint.is_some() && d.path.is_none()).count() + 1;
        let name = crate::i18n::tf!("Picture {n}");
        let mut doc = Document::new(name);
        doc.text.read_only = true;
        doc.disk_stamp = path.as_deref().and_then(super::file_stamp);
        doc.path = path;
        let mut editor = Editor::new(page);
        editor.be_square = self.paint_prefs.be_square;
        editor.dither = self.paint_dither.clone();
        let restore = doc.path.clone();
        doc.paint = Some(Box::new(PaintTab::new(editor)));
        // A blank, untouched tab gives way to it.
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
        if let Some(file) = restore {
            self.paint_reference_restore(&file);
        }
    }

    /// A new picture of this format, with Paint's own palette.
    pub(super) fn open_paint_new(&mut self, format: Format) {
        self.open_paint_new_with(format, None);
    }

    /// A new picture, with a palette loaded from a file in place of the machine's own when one is given.
    pub(super) fn open_paint_new_with(&mut self, mut format: Format, colours: Option<&[crate::paint::palette::Rgb]>) {
        if let Some(i) = clash_group(&format) {
            format.clash = self.paint_prefs.clash[i];
        }
        let id = format.id;
        self.paint_recent.retain(|r| r != id);
        self.paint_recent.insert(0, id.to_string());
        self.paint_recent.truncate(MOST_RECENT_PICTURES);
        let mut page = editor::new_page(format);
        if let Some(colours) = colours {
            super::paint_import::apply_palette(&mut page.palette, colours);
        }
        self.open_paint_page(page, None);
        self.save_settings_if_changed();
    }

    /// A picture file opened in Paint: an OpenRaster file, or a flat picture (IFF, PNG, JPEG, BMP, WebP) as a single layer.
    pub(super) fn open_paint_file(&mut self, path: &Path) -> bool {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self.docs.iter().position(|d| d.paint.is_some() && d.path.as_deref().is_some_and(|p| same_path(p, &full))) {
            self.active = i;
            return true;
        }
        let name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&full).map_err(|e| e.to_string()).and_then(|bytes| files::load_with_template(&name, bytes)) {
            Ok((page, template)) if page.is_ham() && template.is_some() && self.paint_prefs.ham_open != paint_ham_host::HamOpen::Ham => {
                // A HAM picture from an IFF file: as HAM, or as the colours it shows, as the Prefs or the person say.
                let ask = paint_ham_host::HamAsk::new(full.clone(), name.clone(), page, template);
                if self.paint_prefs.ham_open == paint_ham_host::HamOpen::TrueColour {
                    self.paint_ham_opened(ask, paint_ham_host::HamOpen::TrueColour);
                } else {
                    self.paint_ham_ask = Some(Box::new(ask));
                }
                true
            }
            Ok((page, template)) => {
                // A flat picture is a picture to edit, not a file to save over by accident: it keeps its place, and the save
                // says what is lost.
                self.open_paint_page(page, Some(full.clone()));
                if let Some(tab) = self.paint_tab() {
                    tab.template = template;
                }
                self.note_recent_file(&full);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", crate::i18n::tf!("Couldn't open {}.\n\n{e}", full.display()));
                false
            }
        }
    }

    // ---------- Saving ----------

    /// Saves the picture over its file, or asks where when it has none yet.
    pub(super) fn paint_save(&mut self, index: usize) -> bool {
        // A picture joined to a sound file's tags is put back there.
        if self.docs[index].paint.as_deref().is_some_and(|t| t.tag_link.is_some()) {
            return self.paint_put_back_tags(index);
        }
        match self.docs[index].path.clone() {
            Some(path) => self.paint_write_asking(index, &path, false),
            None => self.paint_save_as(index),
        }
    }

    /// The types of the Save As box: the name's ending picks which one is written.
    pub(super) fn paint_save_dialog(stem: &str, machine: &str) -> crate::sys_dialogs::FileDialog {
        use crate::i18n::tr;
        // A cell machine's picture is offered its own files first, and they are what the name's ending then asks for.
        let first = cell_files::CellFile::for_format(machine).first().map_or("ora", |k| k.extension());
        Self::machine_filters(crate::sys_dialogs::file_dialog().set_title(tr("Save picture")).set_file_name(format!("{stem}.{first}")), machine)
            .add_filter(tr("OpenRaster picture (keeps layers)"), &["ora"])
            .add_filter(tr("IFF ILBM picture (Amiga)"), &["iff", "lbm", "ilbm", "pbm"])
            .add_filter(tr("PNG picture"), &["png"])
            .add_filter(tr("JPEG picture"), &["jpg", "jpeg"])
            .add_filter(tr("BMP picture"), &["bmp"])
            .add_filter(tr("WebP picture"), &["webp"])
            .add_filter(tr("Windows icon"), &["ico"])
            .add_filter(tr("PCX picture (PC Paintbrush)"), &["pcx"])
            .add_filter(tr("Photoshop picture (keeps layers)"), &["psd"])
            .add_filter(tr("Amiga Workbench icon"), &["info"])
            .add_filter(tr("Atari ST Degas picture"), &["pi1", "pi2", "pi3"])
            .add_filter(tr("Atari ST Degas Elite picture (packed)"), &["pc1", "pc2", "pc3"])
    }

    /// The types of a cell machine's own files (none for the other pictures).
    pub(super) fn machine_filters(mut dialog: crate::sys_dialogs::FileDialog, machine: &str) -> crate::sys_dialogs::FileDialog {
        use crate::i18n::tr;
        use cell_files::CellFile;
        if crate::paint::bsave::supports(machine) {
            dialog = dialog.add_filter(tr("BSAVE screen dump (.bsv)"), &["bsv"]);
        }
        for kind in CellFile::for_format(machine) {
            dialog = match kind {
                CellFile::Scr if machine == "zx-timex-hicolour" => dialog.add_filter(tr("Timex hi-colour screen (.scr)"), &["scr"]),
                CellFile::Scr => dialog.add_filter(tr("ZX Spectrum screen (.scr)"), &["scr"]),
                CellFile::Tap => dialog.add_filter(tr("ZX Spectrum tape with the screen (.tap)"), &["tap"]),
                CellFile::Koala => dialog.add_filter(tr("Commodore 64 Koala Painter picture"), &["koa", "kla"]),
                CellFile::ArtStudio => dialog.add_filter(tr("Commodore 64 Art Studio hires picture"), &["art", "aas"]),
                CellFile::AdvancedArtStudio => dialog.add_filter(tr("Commodore 64 Art Studio multicolour picture"), &["ocp"]),
                CellFile::Sc2 => dialog.add_filter(tr("MSX screen 2 picture (.sc2)"), &["sc2"]),
            };
        }
        dialog
    }

    /// File, Export, Machine file: the picture saved as its machine's file, leaving the picture's own file as it is.
    pub(super) fn paint_export_machine(&mut self, index: usize) -> bool {
        use crate::i18n::tr;
        let Some(machine) = self.docs[index].paint.as_deref().map(|t| t.editor.page.format.id) else { return false };
        let first = cell_files::CellFile::for_format(machine).first().map_or("bsv", |k| k.extension());
        let stem = self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| tr("Picture").to_string(), |s| s.to_string_lossy().into_owned());
        let dialog = Self::machine_filters(crate::sys_dialogs::file_dialog().set_title(tr("Export machine file")).set_file_name(format!("{stem}.{first}")), machine);
        let Some(path) = dialog.save_file() else { return false };
        self.paint_write_machine(index, &path)
    }

    /// Writes the picture as a machine file without making it the picture's file.
    pub(super) fn paint_write_machine(&mut self, index: usize, path: &Path) -> bool {
        let Some(tab) = self.docs[index].paint.as_deref() else { return false };
        let page = &tab.editor.page;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let result = match cell_files::CellFile::of_name(&path.to_string_lossy(), page.format.id) {
            Some(kind) => cell_files::encode(page, kind, &name),
            None if files::FileKind::of_name(&path.to_string_lossy()) == Some(files::FileKind::Bsave) => crate::paint::bsave::bsave_bytes(page),
            None => Err(crate::i18n::tr("The name's ending isn't one of this machine's picture files.").to_string()),
        };
        match result.and_then(|b| crate::codec::write_file(path, &b).map_err(|e| e.to_string())) {
            Ok(()) => {
                self.note_recent_file(path);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        }
    }

    pub(super) fn paint_save_as(&mut self, index: usize) -> bool {
        if self.paint_is_skin(index) {
            return self.paint_skin_save_as(index);
        }
        if let Some(done) = self.paint_save_tiles_as(index) {
            return done;
        }
        if let Some(done) = self.paint_save_charset_as(index) {
            return done;
        }
        let machine = self.docs[index].paint.as_deref().map_or("", |t| t.editor.page.format.id);
        let stem = self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| crate::i18n::tr("Picture").to_string(), |s| s.to_string_lossy().into_owned());
        match Self::paint_save_dialog(&stem, machine).save_file() {
            Some(path) => self.paint_write_asking(index, &path, true),
            None => false,
        }
    }

    /// Saves, but first puts up the small options box for JPEG (its quality) and WebP (lossless or lossy) when
    /// that is asked for: always from Save As, and once for a picture when saved with Save. The save follows the box.
    pub(super) fn paint_write_asking(&mut self, index: usize, path: &Path, force: bool) -> bool {
        // A skin is saved as a skin (a classic skin's file).
        if self.paint_is_skin(index) && super::paint_skin_host::is_wsz(path) {
            return self.paint_skin_write(index, path);
        }
        // A tile open on its own goes back to the map first: the map is what's saved.
        if let Some(tab) = self.docs[index].paint.as_deref_mut() {
            tab.close_tile_view();
        }
        // A tile map saved as a tile map.
        if let Some(done) = self.paint_write_tiles(index, path) {
            return done;
        }
        if let Some(done) = self.paint_write_charset(index, path) {
            return done;
        }
        // A picture with see-through places is asked what to do with them first.
        if self.paint_see_through_asked(index, path, force) {
            return false;
        }
        let kind = files::FileKind::of_name(&path.to_string_lossy());
        if kind == Some(files::FileKind::Icon)
            && let Some(tab) = self.docs[index].paint.as_deref()
            && (force || !tab.options_asked)
        {
            let state = paint_more_files_host::MoreState::icon(path.to_path_buf(), &tab.editor.page);
            self.paint_box = Some(Box::new(paint_files_host::FileBox::more(index, state)));
            return false;
        }
        if matches!(kind, Some(files::FileKind::Jpeg | files::FileKind::Webp))
            && let Some(tab) = self.docs[index].paint.as_deref()
            && (force || !tab.options_asked)
        {
            let transparent = files::has_transparency(&tab.editor.page);
            let webp = tab.webp.unwrap_or(self.assets.webp);
            self.paint_box = Some(Box::new(paint_files_host::FileBox::options(index, path.to_path_buf(), kind == Some(files::FileKind::Jpeg), tab.jpeg_quality, webp, transparent)));
            return false;
        }
        self.paint_write(index, path)
    }

    /// Writes the picture as the name's ending says: OpenRaster keeps the layers; the rest are flat.
    pub(super) fn paint_write(&mut self, index: usize, path: &Path) -> bool {
        use files::FileKind;
        let session_webp = self.assets.webp;
        let Some(tab) = self.docs[index].paint.as_deref_mut() else { return false };
        let kind = FileKind::of_name(&path.to_string_lossy()).unwrap_or(FileKind::OpenRaster);
        let layered = tab.editor.page.layers.len() > 1;
        // What was chosen for the see-through places: the picture to write, and a sprite's mask.
        // A tile map painted with pens is saved as the picture of its colours.
        let picture = tab.editor.page.tile_map().filter(|t| t.pens).and_then(|_| tab.editor.page.tile_picture());
        let source = picture.as_ref().unwrap_or(&tab.editor.page);
        let prepared = tab.see_through.filter(|_| crate::paint::seethrough::asks(kind)).map(|c| (crate::paint::seethrough::prepare(source, &c, kind), c.inverted));
        let page = prepared.as_ref().map_or(source, |(p, _)| &p.page);
        // What shows through a JPEG's see-through parts: the background colour.
        let background = page.palette.colours.get(usize::from(tab.editor.bg)).copied().filter(|_| page.is_indexed()).unwrap_or([255, 255, 255]);
        let machine = cell_files::CellFile::of_name(&path.to_string_lossy(), page.format.id);
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = if let Some(k) = machine {
            cell_files::encode(page, k, &stem)
        } else if cell_files::is_cell_name(&path.to_string_lossy()) {
            Err(crate::i18n::tr("The name's ending isn't one of this machine's picture files.").to_string())
        } else {
            match kind {
            FileKind::OpenRaster => files::ora_bytes(page),
            FileKind::Png => super::paint_seethrough_host::png_for(page, tab.see_through.as_ref().filter(|_| prepared.is_some())),
            FileKind::Jpeg => files::jpeg_bytes(page, tab.jpeg_quality, background),
            FileKind::Bmp => files::bmp_bytes(page),
            FileKind::Webp => files::webp_bytes(page, tab.webp.unwrap_or(session_webp)),
            FileKind::Ico => crate::paint::iconset::windows_icon(page),
            FileKind::Iff => files::iff_bytes(page, tab.template.as_ref()),
            FileKind::Pcx => crate::paint::pcx_file::pcx_bytes(page),
            FileKind::Bsave => crate::paint::bsave::bsave_bytes(page),
            FileKind::Psd => crate::paint::psd::psd_bytes(page),
            FileKind::Degas => crate::paint::degas::degas_bytes(page, false),
            FileKind::DegasPacked => crate::paint::degas::degas_bytes(page, true),
            // An icon keeps the kind it was, when it is saved without the box asking (a picture saved again).
            FileKind::Icon => {
                let existing = std::fs::read(path).ok();
                let make = existing.as_deref().and_then(crate::paint::icon_file::make_of).or_else(|| crate::paint::icon_file::make_for_format(&page.format)).unwrap_or(crate::amiga_icon::Make::Classic4);
                crate::paint::icon_file::icon_bytes(page, make, existing.as_deref())
            }
            FileKind::Neo => Err(crate::i18n::tr("NEOchrome pictures can be opened but not saved: Degas pictures (.pi1, .pc1) are the ST's pictures Paint saves.").to_string()),
            FileKind::Aseprite => Err(crate::i18n::tr("Aseprite pictures can be opened but not saved: OpenRaster or Photoshop files keep the layers.").to_string()),
            }
        };
        let path = if path.extension().is_none() { path.with_extension("ora") } else { path.to_path_buf() };
        let mut result = bytes.and_then(|b| crate::codec::write_file(&path, &b).map_err(|e| e.to_string()));
        // A sprite's mask goes beside it.
        if result.is_ok()
            && let Some((made, inverted)) = &prepared
            && let Some(solid) = &made.mask
        {
            result = super::paint_seethrough_host::write_mask(&path, kind, &made.page, solid, *inverted);
        }
        match result {
            Ok(()) => {
                if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                    tab.editor.mark_saved();
                }
                self.docs[index].path = Some(path.clone());
                self.docs[index].disk_stamp = super::file_stamp(&path);
                self.note_recent_file(&path);
                if (kind.is_flat() || machine.is_some()) && layered && !self.paint_png_told {
                    self.paint_png_told = true;
                    self.message("Limonite Paint", crate::i18n::tr("This kind of file holds one flat picture, so the layers were joined in the file. Layers are kept only in an OpenRaster (.ora) file: choose Save As and the OpenRaster type to keep them.").to_string());
                }
                true
            }
            Err(e) => {
                self.message("Limonite Paint", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        }
    }

    // ---------- The screen ----------

    /// Draws the Paint tab in front.
    pub(super) fn paint_view(&mut self, ui: &mut Ui, input_on: bool) {
        let index = self.active;
        let Some(mut tab) = self.docs[index].paint.take() else { return };
        // The dither is one setting for every picture, kept with the settings: a tab just come to takes it.
        if self.paint_dither_doc != Some(self.docs[index].id) {
            tab.editor.dither = self.paint_dither.clone();
            self.paint_dither_doc = Some(self.docs[index].id);
        }
        let blocked = !matches!(self.dialog, Dialog::None) || self.paint_see.is_some() || self.paint_adjust.is_some() || self.paint_new.is_some() || self.paint_box.is_some() || self.paint_import.is_some() || self.paint_reduce.is_some() || self.paint_resize.is_some() || self.paint_effects.is_some() || self.paint_shared.is_some() || self.paint_palfile.is_some();
        // The tile grid and shading are Prefs too, set from the Tiles panel.
        (tab.tiles_view.grid, tab.tiles_view.shade) = (self.paint_prefs.tile_grid, self.paint_prefs.tile_shade);
        tab.draw(ui, &self.paint_prefs, input_on && !blocked);
        if (tab.tiles_view.grid, tab.tiles_view.shade) != (self.paint_prefs.tile_grid, self.paint_prefs.tile_shade) {
            (self.paint_prefs.tile_grid, self.paint_prefs.tile_shade) = (tab.tiles_view.grid, tab.tiles_view.shade);
            self.save_settings_if_changed();
        }
        if tab.editor.dither != self.paint_dither {
            self.paint_dither = tab.editor.dither.clone();
        }
        let adjust = std::mem::take(&mut tab.adjust_wanted);
        let skin_ask = tab.skin.as_deref_mut().and_then(|s| s.ask.take());
        self.docs[index].paint = Some(tab);
        if let Some(ask) = skin_ask {
            self.paint_skin_ask(index, ask);
        }
        if adjust && self.paint_adjust.is_none() {
            self.open_paint_adjust();
        }
    }

    // ---------- Keys ----------

    /// The keys of a Paint tab in front: its own take them before the editor's do, so a key typed in a text box
    /// (a layer's name, the New picture box) never paints.
    pub(super) fn paint_keys(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        if !self.paint_front() || !matches!(self.dialog, Dialog::None) || self.paint_new.is_some() || self.paint_box.is_some() || self.paint_import.is_some() || self.paint_reduce.is_some() || self.paint_resize.is_some() || self.paint_effects.is_some() || self.paint_shared.is_some() || self.paint_palfile.is_some() || self.pending.is_some() || ctx.egui_wants_keyboard_input() || self.docs[self.active].paint.as_deref().is_some_and(|t| t.tool_box.is_some()) {
            return;
        }
        let index = self.active;
        let mut asks: Vec<Ask> = Vec::new();
        let mut commands: Vec<Command> = Vec::new();
        let Some(tab) = self.docs[index].paint.as_deref_mut() else { return };
        // The keys given to Paint's actions in the Keyboard shortcuts box, if any: a key typed is turned into the
        // one the action has by default, which is what the handling below knows.
        let remap = crate::user_keys::with(|layer| if layer.sections().is_empty() { crate::section_keys::Remap::default() } else { crate::section_keys::remap(layer.sections(), crate::section_keys::PAINT) });
        ctx.input_mut(|i| {
            let alt_down = i.modifiers.alt;
            let events = std::mem::take(&mut i.events);
            let mut keep = Vec::with_capacity(events.len());
            for event in events {
                if !remap.is_empty() {
                    match Self::paint_remapped(&remap, &event, tab.editor.text_editing()) {
                        crate::section_keys::Mapped::Same => {}
                        crate::section_keys::Mapped::Dropped => continue,
                        crate::section_keys::Mapped::To(crate::section_keys::Key::Char(c)) => {
                            if let Some(a) = tab.editor.key_char(c) {
                                asks.push(a);
                            }
                            continue;
                        }
                        crate::section_keys::Mapped::To(crate::section_keys::Key::Stroke(stroke)) => {
                            Self::paint_key(tab, stroke.key, stroke.modifiers(), &mut asks, &mut commands);
                            continue;
                        }
                    }
                }
                match &event {
                    // Text being typed on the page takes what is typed, so its letters don't pick tools.
                    egui::Event::Text(t) if tab.editor.text_editing() => {
                        if !alt_down {
                            tab.editor.type_str(&t.replace(' ', ""));
                        }
                        continue;
                    }
                    egui::Event::Paste(t) if tab.editor.text_editing() => {
                        tab.editor.type_str(t);
                        continue;
                    }
                    egui::Event::Text(t) => {
                        // Alt's letters come as keys; a space is the Space key.
                        if !alt_down {
                            for c in t.chars().filter(|c| *c != ' ' && !c.is_control()) {
                                if let Some(a) = tab.editor.key_char(c) {
                                    asks.push(a);
                                }
                            }
                        }
                        continue;
                    }
                    egui::Event::Key { key, pressed: true, modifiers, .. } if Self::paint_key(tab, *key, *modifiers, &mut asks, &mut commands) => continue,
                    _ => {}
                }
                keep.push(event);
            }
            i.events = keep;
        });
        let mut act = Vec::new();
        for ask in asks {
            match ask {
                Ask::Coords => act.push(PaintAct::Coords),
                other => {
                    if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                        tab.asked(other);
                    }
                }
            }
        }
        for a in act {
            self.paint_act(a);
        }
        if let Some(c) = commands.into_iter().next() {
            self.pending_command = Some(c);
        }
    }

    /// What a changed key means to Paint: a character typed or a key pressed, looked up among the keys given.
    fn paint_remapped(remap: &crate::section_keys::Remap, event: &egui::Event, text_editing: bool) -> crate::section_keys::Mapped {
        use crate::section_keys::{Key, Mapped};
        let key = match event {
            egui::Event::Text(text) if !text_editing => {
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Key::Char(c),
                    _ => return Mapped::Same,
                }
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                let stroke = crate::user_keys::Stroke { ctrl: modifiers.command, shift: modifiers.shift, alt: modifiers.alt, key: *key };
                // A letter or sign pressed on its own is the text event's: it is looked at there.
                if text_editing && !stroke.ctrl && !stroke.alt {
                    return Mapped::Same;
                }
                Key::Stroke(stroke)
            }
            _ => return Mapped::Same,
        };
        remap.map(key)
    }

    /// One key press with the picture in front. Gives whether Paint took it.
    fn paint_key(tab: &mut PaintTab, key: egui::Key, m: egui::Modifiers, asks: &mut Vec<Ask>, commands: &mut Vec<Command>) -> bool {
        use egui::Key;
        // Esc closes a tile open on its own, back to the map.
        if key == Key::Escape && tab.tile_view_open() && !tab.editor.busy() && !tab.editor.text_editing() && !tab.editor.view.show_page {
            tab.close_tile_view();
            return true;
        }
        let editor = &mut tab.editor;
        if editor.text_editing() && !m.command && !m.alt {
            use crate::paint::editor::TextMove;
            match key {
                Key::Space => editor.type_char(' '),
                Key::Enter => editor.type_char('\n'),
                Key::Backspace => editor.text_backspace(),
                Key::Delete => editor.text_delete(),
                Key::ArrowLeft => editor.text_move(TextMove::Left),
                Key::ArrowRight => editor.text_move(TextMove::Right),
                Key::ArrowUp => editor.text_move(TextMove::Up),
                Key::ArrowDown => editor.text_move(TextMove::Down),
                Key::Home => editor.text_move(TextMove::Home),
                Key::End => editor.text_move(TextMove::End),
                Key::Escape => {
                    editor.commit_text();
                }
                _ => return false,
            }
            return true;
        }
        // Ctrl, Alt and an arrow scroll a cell picture round a pixel at a time (Shift for a cell, with its colours).
        if m.command && m.alt && matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown) && editor.has_bit_cells() {
            let (dx, dy) = match key {
                Key::ArrowLeft => (-1, 0),
                Key::ArrowRight => (1, 0),
                Key::ArrowUp => (0, -1),
                _ => (0, 1),
            };
            editor.scroll_screen(dx, dy, m.shift);
            return true;
        }
        if m.command {
            return match key {
                Key::Z if m.shift => {
                    editor.redo();
                    true
                }
                Key::Z => {
                    editor.undo();
                    true
                }
                Key::Y => {
                    editor.redo();
                    true
                }
                Key::L if !m.shift => {
                    asks.push(Ask::Layers);
                    true
                }
                Key::E if !m.shift => {
                    commands.push(Command::Paint(PaintAct::Effects));
                    true
                }
                Key::R if m.shift => {
                    commands.push(Command::Paint(PaintAct::ReferenceToggle));
                    true
                }
                Key::A if !m.shift => {
                    editor.select_all();
                    true
                }
                Key::D if !m.shift => {
                    editor.deselect();
                    true
                }
                Key::I if m.shift => {
                    editor.invert_selection();
                    true
                }
                Key::T if !m.shift => {
                    editor.begin_transform();
                    true
                }
                Key::C | Key::X if !m.shift => {
                    let cut = key == Key::X;
                    if let Some((w, h, rgba)) = editor.clipboard_copy(cut) {
                        system_clipboard_set(w, h, &rgba);
                    }
                    true
                }
                Key::V if !m.shift => {
                    let system = system_clipboard_get();
                    editor.clipboard_paste(system);
                    true
                }
                // With nothing selected, Ctrl and an arrow nudge the layer (Shift for ten pixels).
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    let (dx, dy) = super::paint_masksel_host::arrow_step(key, m.shift);
                    editor.nudge(dx, dy, true)
                }
                // Limoniter's own command box, which F1 gave up to Paint's modes.
                Key::P if m.shift => {
                    commands.push(Command::CommandPalette);
                    true
                }
                _ => false,
            };
        }
        if m.alt {
            let letter = match key {
                Key::C => 'c',
                Key::D => 'd',
                Key::E => 'e',
                Key::R => 'r',
                Key::N => 'n',
                Key::B => 'b',
                Key::S => 's',
                Key::X => 'x',
                Key::Y => 'y',
                Key::Z => 'z',
                _ => return false,
            };
            editor.key_alt(letter);
            return true;
        }
        match key {
            Key::F1 => editor.set_mode(PaintMode::Matte),
            Key::F2 => editor.set_mode(PaintMode::Color),
            Key::F3 => editor.set_mode(PaintMode::Replace),
            // The other modes, and colour cycling, come in later steps; the keys are Paint's all the same.
            Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::Tab => {}
            Key::F9 => editor.view.title_hidden = !editor.view.title_hidden,
            Key::F10 if m.shift => editor.view.toggle_all_panels(),
            Key::F10 => editor.view.toggle_toolbox(),
            Key::Escape if editor.cell_edit.pasting => editor.cell_edit.pasting = false,
            Key::Escape => {
                if editor.view.show_page {
                    editor.view.show_page = false;
                    editor.view.fit = true;
                } else if editor.busy() || editor.sizing {
                    editor.cancel();
                } else {
                    return false;
                }
            }
            Key::Space => {
                if editor.view.show_page {
                    editor.view.show_page = false;
                    editor.view.fit = true;
                } else if !editor.space() {
                    // Held for a drag to pan: not a press to act on.
                    return true;
                }
            }
            Key::Enter => {
                if !editor.enter() {
                    return false;
                }
            }
            Key::Backspace if matches!(editor.gesture, editor::Gesture::Polygon { .. }) => editor.remove_corner(),
            // Delete clears a selection; with none, it is Deluxe Paint's key for the arrow cursor.
            Key::Delete if editor.selection.is_some() => {
                editor.delete_selection();
            }
            Key::Delete => editor.view.arrow_cursor = !editor.view.arrow_cursor,
            Key::Home => editor.key_help(),
            // With a selection tool in hand, the arrows nudge the selection's pixels (Shift for ten).
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                if !m.alt && {
                    let (dx, dy) = super::paint_masksel_host::arrow_step(key, m.shift);
                    editor.nudge(dx, dy, false)
                } => {}
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                // The page moves under the screen by a step, or a screenful with Alt.
                let step = if m.alt { 300.0 } else { 24.0 };
                let (dx, dy) = match key {
                    Key::ArrowLeft => (step, 0.0),
                    Key::ArrowRight => (-step, 0.0),
                    Key::ArrowUp => (0.0, step),
                    _ => (0.0, -step),
                };
                editor.view.pan = (editor.view.pan.0 + dx, editor.view.pan.1 + dy);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn paint_tab_ref(&self) -> Option<&PaintTab> {
        self.docs.get(self.active).and_then(|d| d.paint.as_deref())
    }

    // ---------- Brush files ----------

    fn paint_load_brush(&mut self) {
        use crate::i18n::tr;
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Load brush")).add_filter(tr("Brushes and pictures"), &["bbm", "iff", "lbm", "ilbm", "png"]).pick_file() else { return };
        let result = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| match self.paint_tab() {
            Some(tab) => tab.editor.load_brush(&bytes),
            None => Ok(()),
        });
        if let Err(e) = result {
            self.message("Limonite Paint", crate::i18n::tf!("Couldn't load {}.\n\n{e}", path.display()));
        }
    }

    fn paint_save_brush(&mut self, png: bool) {
        use crate::i18n::tr;
        let Some(tab) = self.paint_tab() else { return };
        let bytes = if png { tab.editor.brush_png() } else { tab.editor.brush_iff() };
        let dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save brush"));
        let dialog = if png { dialog.set_file_name("brush.png").add_filter(tr("PNG picture"), &["png"]) } else { dialog.set_file_name("brush.bbm").add_filter(tr("IFF brush"), &["bbm", "iff"]) };
        let Some(path) = dialog.save_file() else { return };
        let result = bytes.and_then(|b| crate::codec::write_file(&path, &b).map_err(|e| e.to_string()));
        if let Err(e) = result {
            self.message("Limonite Paint", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
        }
    }

    // ---------- Commands ----------

    pub(super) fn paint_can(&self, act: PaintAct) -> bool {
        let doc = &self.docs[self.active];
        match act {
            PaintAct::New | PaintAct::NewTileMap | PaintAct::NewCharset | PaintAct::NewSkin | PaintAct::NewSkinFromUse | PaintAct::SharedPalette | PaintAct::Palettes => true,
            PaintAct::PutBackTags => doc.paint.as_deref().is_some_and(|t| t.tag_link.is_some()),
            PaintAct::OpenThis => !doc.hex_mode && doc.paint.is_none() && doc.path.as_deref().is_some_and(|p| files::is_paint_name(&p.to_string_lossy())) || (doc.paint.is_none() && doc.picture.is_some() && doc.path.is_some()),
            _ => {
                let Some(tab) = doc.paint.as_deref() else { return false };
                let page = &tab.editor.page;
                // A tile map's layers are its map's, and its size its map's and tiles'.
                if page.tiles.is_some()
                    && matches!(act, PaintAct::NewLayer | PaintAct::PlacePicture | PaintAct::PlacePictureFill | PaintAct::PasteAsLayer | PaintAct::DuplicateLayer | PaintAct::DeleteLayer | PaintAct::MergeDown | PaintAct::MergeVisible | PaintAct::Flatten | PaintAct::CropSelection | PaintAct::CropPicture | PaintAct::Resize | PaintAct::CanvasSize | PaintAct::Reduce | PaintAct::Increase | PaintAct::Mask(_) | PaintAct::Select(super::paint_masksel_host::SelectAct::ToLayer(_)))
                {
                    return false;
                }
                match act {
                    PaintAct::ExportTiles => page.tiles.is_some(),
                    PaintAct::DeleteLayer => page.layers.len() > 1,
                    PaintAct::PlacePicture | PaintAct::PasteAsLayer => tab.can_place(),
                    PaintAct::PlacePictureFill => tab.can_place() && tab.editor.selection.is_some(),
                    PaintAct::ExportMachine => !cell_files::CellFile::for_format(page.format.id).is_empty() || crate::paint::bsave::supports(page.format.id),
                    PaintAct::ExportSprites => crate::paint::sprite_out::supports(page),
                    PaintAct::ExportSham => crate::paint::sham::supports(page),
                    PaintAct::Reduce => super::paint_reduce::can_reduce(page),
                    PaintAct::Increase => super::paint_reduce::can_increase(page),
                    PaintAct::CropSelection => tab.editor.selection.is_some(),
                    PaintAct::Plane(act) => tab.plane_can(act),
                    PaintAct::HamValues(on) => page.ham_values_editable() && page.ham_values_mode() != on,
                    PaintAct::HamReencode => page.is_ham() && !page.ham_values_mode(),
                    PaintAct::CellGrid | PaintAct::AttrsOnly | PaintAct::CellTool | PaintAct::SetClash(_) => page.format.cells.is_some(),
                    // The bits of a cell are only the 8-bit machines' kind (two colours, or three and the background).
                    PaintAct::CellColours | PaintAct::NormaliseCells => page.format.cells.is_some_and(|c| c.keeps_bits()),
                    PaintAct::InvertCells => tab.editor.has_selected_cells() && page.format.cells.is_some_and(|c| c.keeps_bits()),
                    PaintAct::SwapCells => tab.editor.has_selected_cells() && page.format.cells.is_some_and(|c| !c.background),
                    PaintAct::SetArtifact(_) => page.format.composite,
                    PaintAct::Cells(a) => self.paint_cell_can(a),
                    PaintAct::Next(a) => self.paint_next_can(a),
                    PaintAct::MergeDown => page.current > 0,
                    PaintAct::MergeVisible | PaintAct::Flatten => page.layers.len() > 1,
                    PaintAct::Brush(_) | PaintAct::SaveBrush | PaintAct::SaveBrushPng => tab.editor.custom.is_some(),
                    PaintAct::Cut | PaintAct::Copy => tab.editor.selection.is_some() || tab.editor.custom.is_some(),
                    PaintAct::ClearSelection => tab.editor.selection.is_some(),
                    PaintAct::FreeTransform => tab.editor.selection.is_some() || tab.editor.custom.is_some(),
                    PaintAct::Mask(a) => tab.mask_can(a),
                    PaintAct::Select(a) => tab.select_can(a),
                    _ => true,
                }
            }
        }
    }

    pub(super) fn paint_act(&mut self, act: PaintAct) {
        match act {
            PaintAct::New => self.paint_new = Some(Box::new(paint_new_host::NewBox::new(&self.paint_recent))),
            PaintAct::NewTileMap => self.open_new_tiles_box(),
            PaintAct::NewCharset => self.open_new_charset_box(),
            PaintAct::NewSkin => self.paint_new_skin(false),
            PaintAct::NewSkinFromUse => self.paint_new_skin(true),
            PaintAct::PutBackTags => {
                self.paint_put_back_tags(self.active);
            }
            PaintAct::ExportTiles => {
                if let Some(tab) = self.paint_tab() {
                    tab.tiles_view.export_open = true;
                }
            }
            PaintAct::ConvertTo => {
                let doc = &self.docs[self.active];
                if let Some(tab) = doc.paint.as_deref() {
                    self.paint_new = Some(Box::new(paint_new_host::NewBox::for_convert(&self.paint_recent, doc.id, tab.editor.page.format.id)));
                }
            }
            PaintAct::ExportRaw => {
                let active = self.active;
                if let Some(tab) = self.paint_tab() {
                    let brush = tab.editor.custom.as_ref().map(|b| b.to_page(&tab.editor.page));
                    let state = paint_files_host::FileBox::raw(active, &tab.editor.page).with_brush(brush);
                    self.paint_box = Some(Box::new(state));
                }
            }
            PaintAct::ExportMachine => {
                self.paint_export_machine(self.active);
            }
            PaintAct::ExportSprites => {
                let stem = self.paint_stem(self.active);
                if let Some(tab) = self.paint_tab() {
                    let state = paint_more_files_host::MoreState::sprites(&tab.editor.page, &stem);
                    self.open_paint_more(state);
                }
            }
            PaintAct::ExportSham => self.paint_export_sham(),
            PaintAct::ExportSvg => self.open_paint_more(paint_more_files_host::MoreState::svg()),
            PaintAct::ExportPdf => self.open_paint_more(paint_more_files_host::MoreState::pdf()),
            PaintAct::SaveIntoDisk => {
                let stem = self.paint_stem(self.active);
                self.open_paint_more(paint_more_files_host::MoreState::disk(&stem));
            }
            PaintAct::ExportIcons => {
                let active = self.active;
                let stem = self.docs[active].path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some(tab) = self.paint_tab() {
                    let state = paint_files_host::FileBox::icons(active, &tab.editor.page, &stem);
                    self.paint_box = Some(Box::new(state));
                }
            }
            PaintAct::OpenThis => {
                if let Some(path) = self.docs[self.active].path.clone() {
                    self.open_paint_file_busy(&path);
                }
            }
            PaintAct::Coords => {
                self.paint_prefs.coords = !self.paint_prefs.coords;
                self.save_settings_if_changed();
            }
            PaintAct::BeSquare => {
                self.paint_prefs.be_square = !self.paint_prefs.be_square;
                self.save_settings_if_changed();
            }
            PaintAct::OriginUl => {
                self.paint_prefs.origin_ul = !self.paint_prefs.origin_ul;
                self.save_settings_if_changed();
            }
            PaintAct::TurnEllipse => {
                self.paint_prefs.turn_ellipse = !self.paint_prefs.turn_ellipse;
                self.save_settings_if_changed();
            }
            PaintAct::HamOpen(choice) => {
                self.paint_prefs.ham_open = choice;
                self.save_settings_if_changed();
            }
            PaintAct::OnOpen(choice) => {
                self.paint_prefs.on_open = choice;
                self.save_settings_if_changed();
            }
            PaintAct::SetClash(clash) => {
                let group = self.paint_tab().and_then(|tab| {
                    tab.editor.set_clash(clash);
                    clash_group(&tab.editor.page.format)
                });
                if let Some(i) = group {
                    self.paint_prefs.clash[i] = clash;
                    self.save_settings_if_changed();
                }
            }
            PaintAct::Cells(a) => self.paint_cell_act(a),
            PaintAct::Next(a) => self.paint_next_act(a),
            PaintAct::NormaliseCells => {
                if let Some(n) = self.paint_tab().map(|tab| tab.editor.normalise_cells()) {
                    let note = if n == 0 { crate::i18n::tr("Every cell's colours are in order already: nothing was changed.").to_string() } else { crate::i18n::tf!("{n} cells were turned round so that the lower colour is the PAPER. The picture looks the same.") };
                    self.message("Limonite Paint", note);
                }
            }
            PaintAct::SetArtifact(n) => {
                if let Some(tab) = self.paint_tab() {
                    tab.editor.page.artifact = n.min(15);
                }
            }
            PaintAct::Reduce => self.open_paint_reduce(),
            PaintAct::Increase => self.open_paint_increase(),
            PaintAct::CropSelection => self.paint_crop(true),
            PaintAct::CropPicture => self.paint_crop(false),
            PaintAct::Resize => self.open_paint_resize(false),
            PaintAct::CanvasSize => self.open_paint_resize(true),
            PaintAct::Effects => self.open_paint_effects(super::paint_effects_host::Mode::Effects),
            PaintAct::StrayPixels => self.open_paint_effects(super::paint_effects_host::Mode::Stray),
            PaintAct::SharedPalette => self.open_paint_shared(),
            PaintAct::Palettes => self.open_paint_palettes(),
            PaintAct::LoadPalette => self.load_paint_palette_file(),
            PaintAct::SavePalette => self.save_paint_palette_file(),
            PaintAct::AdjustColours => self.open_paint_adjust(),
            PaintAct::LoadBrush => self.paint_load_brush(),
            PaintAct::PlacePicture => self.paint_place_dialog(super::paint_place::Fitting::Inside),
            PaintAct::PlacePictureFill => self.paint_place_dialog(super::paint_place::Fitting::Fill),
            PaintAct::PasteAsLayer => {
                self.paint_paste_as_layer(system_clipboard_get());
            }
            PaintAct::ReferencePicture => {
                if let Some(tab) = self.paint_tab() {
                    tab.refs.open = !tab.refs.open;
                }
            }
            PaintAct::ReferenceToggle => {
                if let Some(tab) = self.paint_tab() {
                    tab.reference_toggle();
                }
            }
            PaintAct::SaveBrush | PaintAct::SaveBrushPng => self.paint_save_brush(act == PaintAct::SaveBrushPng),
            other => {
                let Some(tab) = self.paint_tab() else { return };
                let e = &mut tab.editor;
                match other {
                    PaintAct::Clear => {
                        e.clear();
                    }
                    PaintAct::NewLayer => e.new_layer(),
                    PaintAct::DuplicateLayer => e.duplicate_layer(),
                    PaintAct::DeleteLayer => {
                        let at = e.page.current;
                        e.delete_layer(at);
                    }
                    PaintAct::MergeDown => {
                        let at = e.page.current;
                        e.merge_down(at);
                    }
                    PaintAct::MergeVisible => {
                        e.merge_visible();
                    }
                    PaintAct::Flatten => {
                        e.flatten_image();
                    }
                    PaintAct::HideOthers => {
                        let keep = e.page.current;
                        e.hide_others(keep);
                    }
                    PaintAct::ShowAll => e.show_all_layers(),
                    PaintAct::Plane(act) => tab.plane_action(act),
                    PaintAct::ToggleLayers => e.view.layers_open = !e.view.layers_open,
                    PaintAct::ToggleHistory => e.view.history_open = !e.view.history_open,
                    PaintAct::ToggleToolbox => e.view.toggle_toolbox(),
                    PaintAct::ShowPage => tab.asked(Ask::ShowPage),
                    PaintAct::ChooseFont => tab.asked(Ask::FontBox),
                    PaintAct::Grid => e.toggle_grid(),
                    PaintAct::ShowGrid => e.toggle_grid_shown(),
                    PaintAct::GridSettings => tab.asked(Ask::GridBox),
                    PaintAct::Symmetry => e.toggle_symmetry(),
                    PaintAct::SymmetrySettings => tab.asked(Ask::SymmetryBox),
                    PaintAct::SetMode(mode) => e.set_mode(mode),
                    PaintAct::CellGrid => e.toggle_cell_grid(),
                    PaintAct::AttrsOnly => e.toggle_attributes_only(),
                    PaintAct::CellTool => e.toggle_cell_tool(),
                    PaintAct::CellColours => {
                        let shown = e.cell_colours_shown();
                        e.show_cell_colours(!shown);
                    }
                    PaintAct::InvertCells => {
                        e.invert_cells(None);
                    }
                    PaintAct::SwapCells => {
                        e.swap_cells(None);
                    }
                    PaintAct::HamValues(on) => tab.ham_values_mode(on),
                    PaintAct::HamReencode => tab.open_ham_reencode(),
                    PaintAct::Brush(op) => {
                        e.brush_op(op);
                    }
                    PaintAct::AutoTransp => e.auto_transp = !e.auto_transp,
                    PaintAct::DitherOn => e.dither.on = !e.dither.on,
                    PaintAct::DitherInvert => e.dither.invert = !e.dither.invert,
                    PaintAct::DitherBox => tab.dither_box = !tab.dither_box,
                    PaintAct::FillType => tab.fill_box = !tab.fill_box,
                    PaintAct::SpacingBox => tab.spacing_box = !tab.spacing_box,
                    PaintAct::AirbrushBox => tab.airbrush_box = !tab.airbrush_box,
                    PaintAct::BendBox => tab.bend_box = !tab.bend_box,
                    PaintAct::Cut | PaintAct::Copy => {
                        if let Some((w, h, rgba)) = e.clipboard_copy(other == PaintAct::Cut) {
                            system_clipboard_set(w, h, &rgba);
                        }
                    }
                    PaintAct::Paste => {
                        e.clipboard_paste(system_clipboard_get());
                    }
                    PaintAct::SelectAll => e.select_all(),
                    PaintAct::Deselect => e.deselect(),
                    PaintAct::InvertSelection => e.invert_selection(),
                    PaintAct::ClearSelection => {
                        e.delete_selection();
                    }
                    PaintAct::FreeTransform => {
                        e.begin_transform();
                    }
                    PaintAct::Mask(a) => tab.mask_act(a),
                    PaintAct::Select(a) => tab.select_act(a),
                    _ => {}
                }
            }
        }
    }

    /// Whether a menu item of Paint's is ticked, for the items that are switches; None for the rest.
    pub(super) fn paint_ticked(&self, act: PaintAct) -> Option<bool> {
        let e = &self.paint_tab_ref()?.editor;
        match act {
            PaintAct::CellTool => Some(e.tool == editor::Tool::CellColours),
            PaintAct::CellGrid => Some(e.view.cell_grid),
            PaintAct::AttrsOnly => Some(!e.bitmap_shown()),
            PaintAct::CellColours => Some(e.cell_colours_shown()),
            PaintAct::Cells(a) => self.paint_cell_ticked(a),
            _ => None,
        }
    }

    /// Edit's Undo and Redo, on the picture in front.
    pub(super) fn paint_undo(&mut self, redo: bool) {
        if let Some(tab) = self.paint_tab() {
            if redo {
                tab.editor.redo();
            } else {
                tab.editor.undo();
            }
        }
    }

    /// Paint's menus, which are the whole bar while a Paint tab is in front. Gives the first menu's id.
    pub(super) fn paint_menus(&mut self, ui: &mut Ui, chosen: &mut Option<Command>, picks: &mut Vec<menus::Pick>) -> egui::Id {
        use crate::i18n::tr;
        let mut first = None;
        let clash = self.paint_tab_ref().and_then(|t| t.editor.page.format.cells.map(|_| t.editor.page.format.clash));
        let artifact = self.paint_tab_ref().and_then(|t| t.editor.page.format.composite.then_some(t.editor.page.artifact));
        let tables: [(&str, &[menus::Entry]); 8] = [("File", menus::PAINT_FILE), ("Edit", menus::PAINT_EDIT), ("Picture", menus::PAINT_PICTURE), ("Palette", menus::PAINT_PALETTE), ("Brush", menus::PAINT_BRUSH), ("Mode", menus::PAINT_MODE), ("Layer", menus::PAINT_LAYER), ("View", menus::PAINT_VIEW)];
        for (title, entries) in tables {
            self.bar_drawn.push(title);
            let menu = crate::fit::menu_button(ui, tr(title), |ui| {
                ui.set_min_width(menus::MENU_WIDTH);
                self.draw_entries(ui, entries, false, chosen, picks);
                if let ("Mode", Some(now)) = (title, artifact) {
                    ui.separator();
                    ui.label(tr("Artifact colour (the four pixels the second colour writes):"));
                    for n in 0..16u8 {
                        let bits: String = crate::paint::composite::pattern_of(n).iter().map(|b| if *b == 1 { '1' } else { '0' }).collect();
                        let [r, g, b] = crate::paint::composite::artifact_colours()[usize::from(n)];
                        let label = egui::RichText::new(format!("{bits}  \u{25A0}")).monospace().color(egui::Color32::from_rgb(r, g, b));
                        if ui.radio(now == n, label).clicked() {
                            *chosen = Some(Command::Paint(PaintAct::SetArtifact(n)));
                            ui.close();
                        }
                    }
                }
                if let ("Mode", Some(now)) = (title, clash) {
                    ui.separator();
                    ui.label(tr("When a cell would have too many colours:"));
                    for choice in Clash::ALL {
                        if ui.radio(now == choice, tr(choice.name())).clicked() {
                            *chosen = Some(Command::Paint(PaintAct::SetClash(choice)));
                            ui.close();
                        }
                    }
                }
            });
            first.get_or_insert(menu.response.id);
        }
        self.bar_drawn.push("Prefs");
        crate::fit::menu_button(ui, tr("Prefs"), |ui| {
            ui.set_min_width(menus::MENU_WIDTH);
            let p = self.paint_prefs;
            let auto = self.paint_tab_ref().is_some_and(|t| t.editor.auto_transp);
            for (label, on, act) in [(tr("Coords"), p.coords, PaintAct::Coords), (tr("Be Square"), p.be_square, PaintAct::BeSquare), (tr("Origin at the upper left"), p.origin_ul, PaintAct::OriginUl), (tr("Turn ellipses by moving the mouse"), p.turn_ellipse, PaintAct::TurnEllipse), (tr("AutoTransp: a brush's see-through colour is its corners' colour"), auto, PaintAct::AutoTransp)] {
                let mut now = on;
                if ui.checkbox(&mut now, label).clicked() {
                    *chosen = Some(Command::Paint(act));
                    ui.close();
                }
            }
            ui.separator();
            ui.label(tr("When a picture is opened here:"));
            for choice in super::paint_import::OnOpen::ALL {
                if ui.radio(p.on_open == choice, tr(choice.name())).clicked() {
                    *chosen = Some(Command::Paint(PaintAct::OnOpen(choice)));
                    ui.close();
                }
            }
            ui.separator();
            ui.label(tr("When a HAM picture is opened:"));
            for choice in super::paint_ham_host::HamOpen::ALL {
                if ui.radio(p.ham_open == choice, tr(choice.name())).clicked() {
                    *chosen = Some(Command::Paint(PaintAct::HamOpen(choice)));
                    ui.close();
                }
            }
        });
        for (title, entries) in [("Window", menus::WINDOW), ("Help", menus::PAINT_HELP)] {
            self.bar_drawn.push(title);
            crate::fit::menu_button(ui, tr(title), |ui| {
                ui.set_min_width(menus::MENU_WIDTH);
                self.draw_entries(ui, entries, false, chosen, picks);
            });
        }
        first.unwrap_or_else(|| ui.scope_id())
    }

    /// The keys of the normal bar that still work with a Paint tab in front: only the global ones and those of
    /// Paint's own menus. The text editor's (Format, Find, Code and the rest) do nothing.
    pub(super) fn paint_shortcuts(&mut self, ui: &Ui) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let ctx = ui.ctx().clone();
        if !matches!(self.dialog, Dialog::None) || self.paint_new.is_some() || self.paint_box.is_some() || self.paint_import.is_some() || self.paint_reduce.is_some() || self.paint_resize.is_some() || self.paint_effects.is_some() || self.paint_shared.is_some() || self.paint_palfile.is_some() {
            return;
        }
        let ctrl = Modifiers::COMMAND;
        let list = [
            (ctrl, Key::Comma, Command::Settings),
            (ctrl, Key::Q, Command::Quit),
            (Modifiers::CTRL | Modifiers::SHIFT, Key::Tab, Command::UsedFileForward),
            (Modifiers::CTRL, Key::Tab, Command::UsedFileBack),
            (ctrl | Modifiers::SHIFT, Key::S, Command::SaveAs),
            (ctrl, Key::N, Command::Paint(PaintAct::New)),
            (ctrl, Key::O, Command::Open),
            (ctrl, Key::S, Command::Save),
            (ctrl, Key::W, Command::CloseTab),
        ];
        for (modifiers, key, command) in list {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key))) {
                self.pending_command = Some(command);
            }
        }
    }

    /// Text in two fonts on the Paint tab in front, or a symmetrical scribble, for a screenshot.
    pub(super) fn paint_aids_demo(&mut self, what: &str) {
        use crate::paint::editor::{Button, Mods, Tool};
        use crate::paint::text::{Face, FontSpec};
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        let m = Mods::default();
        let (w, h) = (e.page.width as i32, e.page.height as i32);
        if what == "text" {
            e.select_tool(Tool::Text);
            e.fg = 17;
            e.set_font(FontSpec { size: 16, ..FontSpec::default() });
            e.press((12, 10), Button::Left, m);
            e.release((12, 10), m);
            e.type_str("Limonite Paint\nin the Spectrum's ROM font");
            e.commit_text();
            e.fg = 3;
            e.set_font(FontSpec { face: Face::Outline { family: "Hack".into(), file: None }, size: 22, bold: true, underline: true, ..FontSpec::default() });
            e.press((12, 80), Button::Left, m);
            e.release((12, 80), m);
            e.type_str("Hack, crisp, bold");
            e.commit_text();
            e.fg = 8;
            e.set_font(FontSpec { face: Face::Outline { family: "Ubuntu".into(), file: None }, size: 30, italic: true, smooth: true, ..FontSpec::default() });
            e.press((12, 120), Button::Left, m);
            e.release((12, 120), m);
            e.type_str("Ubuntu, smoothed");
            // Left being typed, with its caret.
        } else {
            e.aids.symmetry.on = true;
            e.aids.symmetry.order = 8;
            e.aids.symmetry.mirror = true;
            e.aids.symmetry.centre = (w / 2, h / 2);
            e.select_tool(Tool::Continuous);
            for (colour, a) in [(11u8, 0.0f32), (3, 1.0), (17, 2.0)] {
                e.fg = colour;
                let at = |k: i32| (w / 2 + 30 + k * 3 + (a * 6.0) as i32, h / 2 + ((k as f32 * 0.4 + a).sin() * (14.0 + a * 6.0)) as i32);
                e.press(at(0), Button::Left, m);
                for k in 1..=30 {
                    e.drag(at(k), m);
                }
                e.release(at(30), m);
            }
        }
    }

    /// A little picture on the Paint tab in front, for a screenshot.
    pub(super) fn paint_demo(&mut self, layers: bool) {
        use crate::paint::editor::{Button, Mods, Tool};
        use crate::paint::raster::Style;
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        let m = Mods::default();
        let (w, h) = (e.page.width as i32, e.page.height as i32);
        let stroke = |e: &mut Editor, tool: Tool, fg: u8, a: (i32, i32), b: (i32, i32)| {
            e.fg = fg;
            e.select_tool(tool);
            e.press(a, Button::Left, m);
            e.drag(b, m);
            e.release(b, m);
        };
        stroke(e, Tool::Rectangle(Style::Filled), 17, (0, 0), (w - 1, h * 2 / 3));
        stroke(e, Tool::Rectangle(Style::Filled), 11, (0, h * 2 / 3), (w - 1, h - 1));
        stroke(e, Tool::Circle(Style::Filled), 8, (w * 3 / 4, h / 5), (w * 3 / 4 + h / 10, h / 5));
        stroke(e, Tool::Ellipse(Style::Both), 3, (w / 4, h / 2), (w / 4 + w / 6, h / 2 + h / 10));
        e.select_brush(6);
        stroke(e, Tool::Line, 1, (w / 10, h * 9 / 10), (w * 9 / 10, h * 4 / 5));
        e.select_brush(0);
        e.fg = 2;
        e.select_tool(Tool::Polygon(Style::Filled));
        for p in [(w / 2, h / 4), (w * 3 / 5, h / 2), (w / 2, h * 3 / 5), (w * 2 / 5, h / 2)] {
            e.press(p, Button::Left, m);
            e.release(p, m);
        }
        e.enter();
        e.select_tool(Tool::Continuous);
        e.fg = 1;
        e.press((w / 10, h / 8), Button::Left, m);
        for k in 1..=24 {
            e.drag((w / 10 + k * w / 80, h / 8 + ((k as f32 * 0.5).sin() * 10.0) as i32), m);
        }
        e.release((w / 10 + 24 * w / 80, h / 8), m);
        if layers {
            e.new_layer();
            stroke(e, Tool::Circle(Style::Outline), 5, (w / 3, h / 3), (w / 3 + 20, h / 3));
            e.new_layer();
            e.view.layers_open = true;
            e.view.history_open = true;
        }
    }
}

impl Limoniter {
    /// The demo picture with a brush picked up and held over it, and a selection with its marching ants, for a
    /// screenshot.
    pub(super) fn paint_demo_brush(&mut self) {
        use crate::paint::page::Rect;
        use crate::paint::select::Join;
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        let (w, h) = (e.page.width as i32, e.page.height as i32);
        let r = h / 10 + 2;
        e.pick_up(Rect::new(w * 3 / 4 - r, h / 5 - r, w * 3 / 4 + r + 1, h / 5 + r + 1), None, false, false);
        e.select_shape(editor::SelectShape::Ellipse, (w * 2 / 5 - 12, h / 4 - 8), (w * 3 / 5 + 12, h * 3 / 5 + 8), Join::Replace);
        e.pointer = (w / 4 + 10, h * 3 / 4 - 25);
    }
}

/// The picture on the system clipboard, if there is one: its width, height and red, green, blue and alpha for each
/// pixel. (Tests never touch the system's clipboard.)
#[cfg(not(test))]
fn system_clipboard_get() -> Option<(usize, usize, Vec<u8>)> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    Some((image.width, image.height, image.bytes.into_owned()))
}

#[cfg(test)]
fn system_clipboard_get() -> Option<(usize, usize, Vec<u8>)> {
    None
}

/// Puts a picture on the system clipboard as a PNG (or the system's own form of one).
#[cfg(not(test))]
fn system_clipboard_set(width: usize, height: usize, rgba: &[u8]) {
    let image = arboard::ImageData { width, height, bytes: std::borrow::Cow::Borrowed(rgba) };
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_image(image);
    }
}

#[cfg(test)]
fn system_clipboard_set(_width: usize, _height: usize, _rgba: &[u8]) {}

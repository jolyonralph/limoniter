//! What a Paint tab looks like and how the mouse works on it: the page (with the pixel shape, zoom at the pointer,
//! Space-drag to pan and the Magnify split), the Title Bar over its top, the Toolbox over its right edge with the
//! Color Indicator and the palette, and the Layers and History panels beside the Toolbox. The picture and its
//! tools are `paint::editor`; this only shows them and turns the pointer into presses, drags and releases.

use super::paint_host::{PaintPrefs, PlaneAct};
use super::*;
use crate::i18n::tr;
use crate::paint::brush::{PaintMode, Spacing};
use crate::paint::editor::{Ask, BUILT_IN, Button as Pen, Editor, Gesture, Magnify, Mods, SelectShape, Tool, ZOOMS};
use crate::paint::flatten::{self, Flat};
use crate::paint::icons::{self, Icon};
use crate::paint::page::{Blend, Ink, Props, Rect as PRect, Surface};
use crate::paint::raster::{Pt, Style};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};

pub(super) const TOOLBOX_WIDTH: f32 = 76.0;
const TITLE_HEIGHT: f32 = 22.0;
const SIDE_WIDTH: f32 = 224.0;

/// The buttons of the Toolbox, in the Deluxe Paint order: two to a row, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Dotted,
    Continuous,
    Line,
    Curve,
    Fill,
    Airbrush,
    Rectangle,
    Circle,
    Ellipse,
    Polygon,
    BrushSelector,
    Text,
    Grid,
    Symmetry,
    Magnify,
    Zoom,
    Undo,
    Clear,
}

pub(super) const ROWS: [(Slot, Slot); 9] =
    [(Slot::Dotted, Slot::Continuous), (Slot::Line, Slot::Curve), (Slot::Fill, Slot::Airbrush), (Slot::Rectangle, Slot::Circle), (Slot::Ellipse, Slot::Polygon), (Slot::BrushSelector, Slot::Text), (Slot::Grid, Slot::Symmetry), (Slot::Magnify, Slot::Zoom), (Slot::Undo, Slot::Clear)];

impl Slot {
    fn icon(self) -> Icon {
        match self {
            Slot::Dotted => Icon::Dotted,
            Slot::Continuous => Icon::FreehandHalves,
            Slot::Line => Icon::Line,
            Slot::Curve => Icon::Curve,
            Slot::Fill => Icon::Fill,
            Slot::Airbrush => Icon::Airbrush,
            Slot::Rectangle => Icon::RectangleHalves,
            Slot::Circle => Icon::CircleHalves,
            Slot::Ellipse => Icon::EllipseHalves,
            Slot::Polygon => Icon::PolygonHalves,
            Slot::BrushSelector => Icon::BrushSelector,
            Slot::Text => Icon::Text,
            Slot::Grid => Icon::Grid,
            Slot::Symmetry => Icon::Symmetry,
            Slot::Magnify => Icon::Magnify,
            Slot::Zoom => Icon::Zoom,
            Slot::Undo => Icon::Undo,
            Slot::Clear => Icon::Clear,
        }
    }

    /// The five buttons with an outline half and a filled half.
    fn halves(self) -> bool {
        matches!(self, Slot::Continuous | Slot::Rectangle | Slot::Circle | Slot::Ellipse | Slot::Polygon)
    }

    /// Which version of its shape a split button has chosen, or `None` while another tool is in hand (and the button
    /// shows its diagonal split).
    pub(super) fn stage(self, tool: Tool) -> Option<Style> {
        match (self, tool) {
            (Slot::Continuous, Tool::Continuous) => Some(Style::Outline),
            (Slot::Continuous, Tool::FilledFreehand(s)) | (Slot::Rectangle, Tool::Rectangle(s)) | (Slot::Circle, Tool::Circle(s)) | (Slot::Ellipse, Tool::Ellipse(s)) | (Slot::Polygon, Tool::Polygon(s)) => Some(s),
            _ => None,
        }
    }

    /// What a click on a split button chooses: its outline when it isn't chosen, then filled, then filled and
    /// outlined, then the outline again.
    pub(super) fn next_stage(self, tool: Tool) -> Style {
        match self.stage(tool) {
            None | Some(Style::Both) => Style::Outline,
            Some(Style::Outline) => Style::Filled,
            Some(Style::Filled) => Style::Both,
        }
    }

    /// The tool of a split button in a style.
    pub(super) fn tool_in(self, style: Style) -> Option<Tool> {
        match (self, style) {
            (Slot::Continuous, Style::Outline) => Some(Tool::Continuous),
            _ => self.tool(style != Style::Outline, style == Style::Both),
        }
    }

    /// The icon on the button now: for a split button with one of its tools in hand, that version whole.
    fn icon_now(self, tool: Tool) -> Icon {
        match self.stage(tool).and_then(|s| icons::whole_of(self.icon(), s)) {
            Some(whole) => whole,
            None => self.icon(),
        }
    }

    /// The hover text: the usual one, or with a split button chosen, what another click does.
    fn hover(self, tool: Tool) -> String {
        let Some(_) = self.stage(tool) else {
            return self.name().to_string();
        };
        let name = match self {
            Slot::Continuous => tr("Freehand (d)"),
            Slot::Rectangle => tr("Rectangle (r)"),
            Slot::Circle => tr("Circle (c)"),
            Slot::Ellipse => tr("Ellipse (e)"),
            _ => tr("Polygon"),
        };
        let next = match self.next_stage(tool) {
            Style::Outline => tr("the outline"),
            Style::Filled => tr("filled"),
            Style::Both => tr("filled and outlined"),
        };
        crate::i18n::tf!("{name}: click again for {next}")
    }

    /// Whether Paint has this button's tool yet.
    pub(super) fn built(self) -> bool {
        true
    }

    fn tool(self, filled: bool, alt: bool) -> Option<Tool> {
        let style = if alt && filled {
            Style::Both
        } else if filled {
            Style::Filled
        } else {
            Style::Outline
        };
        Some(match self {
            Slot::Dotted => Tool::Dotted,
            Slot::Continuous if filled => Tool::FilledFreehand(style),
            Slot::Continuous => Tool::Continuous,
            Slot::Line => Tool::Line,
            Slot::Curve => Tool::Curve,
            Slot::Fill => Tool::Fill,
            Slot::Rectangle => Tool::Rectangle(style),
            Slot::Circle => Tool::Circle(style),
            Slot::Ellipse => Tool::Ellipse(style),
            Slot::Polygon => Tool::Polygon(style),
            Slot::Text => Tool::Text,
            Slot::Airbrush => Tool::Airbrush,
            Slot::BrushSelector => Tool::PickBrush(false),
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Slot::Dotted => tr("Dotted freehand (s); double-click for joined-up freehand"),
            Slot::Continuous => tr("Continuous freehand (d), filled freehand shape (D)"),
            Slot::Line => tr("Straight line (v)"),
            Slot::Curve => tr("Curve (q)"),
            Slot::Fill => tr("Fill (f); right-click for its Fill Type"),
            Slot::Airbrush => tr("Airbrush: sprays the brush; right-click for its size and flow"),
            Slot::Rectangle => tr("Rectangle: outline (r), filled (R); Alt for filled and outlined"),
            Slot::Circle => tr("Circle: outline (c), filled (C); Alt for filled and outlined"),
            Slot::Ellipse => tr("Ellipse: outline (e), filled (E); Alt for filled and outlined"),
            Slot::Polygon => tr("Polygon: outline, filled; click corners, Enter or the first corner finishes"),
            Slot::BrushSelector => tr("Brush selector (b): drag to pick up a brush, left button copies and right cuts; click again for the polygon; right-click for the selection tools"),
            Slot::Text => tr("Text (t); right-click for its font (T)"),
            Slot::Grid => tr("Grid (g); right-click for its size and offset"),
            Slot::Symmetry => tr("Symmetry (/); right-click for its settings"),
            Slot::Magnify => tr("Magnify (m)"),
            Slot::Zoom => tr("Zoom: click for more (>), right-click for less (<)"),
            Slot::Undo => tr("Undo (u, Ctrl+Z)"),
            Slot::Clear => tr("Clear the layer to the background colour (K)"),
        }
    }

    /// Whether the button shows as chosen with this tool in hand.
    fn chosen(self, tool: Tool) -> bool {
        match (self, tool) {
            (Slot::Text, Tool::Text) => true,
            (Slot::Airbrush, Tool::Airbrush) | (Slot::BrushSelector, Tool::PickBrush(_) | Tool::Select(_)) | (Slot::Dotted, Tool::Dotted) | (Slot::Line, Tool::Line) | (Slot::Curve, Tool::Curve) | (Slot::Fill, Tool::Fill) => true,
            _ => self.stage(tool).is_some(),
        }
    }
}

/// Everything a click can land on, for the tests to find.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Brush(usize),
    Slot(Slot),
    Indicator,
    Swatch(u8),
    LayerRow(usize),
    LayerEye(usize),
    LayerLock(usize),
    LayerNew,
    LayerCopy,
    LayerDelete,
    LayerMerge,
    LayerUp,
    LayerDown,
    Step(usize),
    /// The little arrow that opens a layer's bitplane rows.
    PlanesArrow(usize),
    /// A bitplane's row, and its eye.
    Plane(u8),
    PlaneEye(u8),
    /// The 1 (set) and 0 (clear) inks that take the palette's place on a bitplane, and the way back.
    PlaneInk(u8),
    PlaneBack,
    /// A layer's mask thumbnail in the Layers panel.
    MaskThumb(usize),
    /// The eyes of a cell page's Cell colours and Bitmap rows in the Layers panel.
    CellColoursEye,
    BitmapEye,
}

/// How the page's pixels map to the screen in one view.
#[derive(Clone, Copy, Debug)]
pub(super) struct Xf {
    pub(super) clip: Rect,
    pub(super) origin: Pos2,
    pub(super) sx: f32,
    pub(super) sy: f32,
}

impl Xf {
    fn page_f(&self, p: Pos2) -> (f32, f32) {
        ((p.x - self.origin.x) / self.sx, (p.y - self.origin.y) / self.sy)
    }

    pub(super) fn page_pt(&self, p: Pos2) -> Pt {
        let (x, y) = self.page_f(p);
        (x.floor() as i32, y.floor() as i32)
    }

    /// The middle of a page pixel on the screen.
    #[cfg(test)]
    pub(super) fn centre_of(&self, p: Pt) -> Pos2 {
        pos2(self.origin.x + (p.0 as f32 + 0.5) * self.sx, self.origin.y + (p.1 as f32 + 0.5) * self.sy)
    }

    fn rect_of(&self, p: Pt) -> Rect {
        Rect::from_min_size(pos2(self.origin.x + p.0 as f32 * self.sx, self.origin.y + p.1 as f32 * self.sy), vec2(self.sx, self.sy))
    }

    /// Where a brush of `size` page pixels with its top left at `at` shows on the screen, in the shape of the pixels
    /// it paints: each page pixel as wide as the pixel's shape (the view's own scale has it), and widened to whole
    /// machine pixels of `unit` page pixels where the machine's pixel is several of the page's (a tile map's C64
    /// multicolour characters keep eight page pixels, painted two at a time).
    pub(super) fn brush_rect(&self, at: Pt, size: (i32, i32), unit: i32) -> Rect {
        let unit = unit.max(1);
        let left = at.0.div_euclid(unit) * unit;
        let right = (at.0 + size.0 - 1).div_euclid(unit) * unit + unit - 1;
        Rect::from_min_max(self.rect_of((left, at.1)).min, self.rect_of((right, at.1 + size.1 - 1)).max)
    }
}

/// One Paint tab: the picture being edited and what is showing of it.
pub(super) struct PaintTab {
    pub(super) editor: Editor,
    pub(super) flat: Flat,
    pub(super) texture: Option<egui::TextureHandle>,
    preview_texture: Option<egui::TextureHandle>,
    pub(super) name: String,
    /// Where each thing was drawn this frame, for finding what a click lands on.
    pub(super) hits: Vec<(Hit, Rect)>,
    pub(super) views: Vec<Xf>,
    pub(super) chrome: Vec<Rect>,
    /// The page's area on the screen, last drawn.
    pub(super) area: Rect,
    gesture_view: usize,
    pub(super) active: Option<Pen>,
    panning: bool,
    scroll: f32,
    layer_drag: Option<usize>,
    renaming: Option<(usize, String)>,
    /// The layer whose bitplane rows are open in the Layers panel.
    pub(super) planes_open: Option<usize>,
    /// Where the middle button went down and whether it has moved since (a click picks a colour; a drag pans).
    middle_from: Option<(Pos2, bool)>,
    /// The name box asks for the keyboard until it has it.
    rename_focus: bool,
    pub(super) fill_box: bool,
    /// The Dither box is open.
    pub(super) dither_box: bool,
    /// The palette colours chosen with Shift and Ctrl, the one Shift runs from, and a wish to open Adjust these colours.
    pub(super) palette_sel: Vec<u8>,
    pub(super) palette_anchor: Option<u8>,
    pub(super) adjust_wanted: bool,
    /// What to do with see-through places when saving, once chosen for this picture.
    pub(super) see_through: Option<crate::paint::seethrough::Choice>,
    /// The See-through box has just been answered, so the save that follows needn't ask again.
    pub(super) see_just_asked: bool,
    opacity_edit: Option<(usize, u8)>,
    /// The Spacing, Airbrush and Bend boxes are open.
    pub(super) spacing_box: bool,
    pub(super) airbrush_box: bool,
    pub(super) bend_box: bool,
    /// The IFF file this picture came from, so that saving it again keeps the chunks Paint doesn't know.
    pub(super) template: Option<crate::paint::ilbm::Ilbm>,
    /// The JPEG quality chosen in the options box (1 to 100).
    pub(super) jpeg_quality: u8,
    /// Lossless or lossy WebP, once chosen in the options box for this picture; until then the session's last choice.
    pub(super) webp: Option<crate::webp_lossy::Choice>,
    /// The options box of JPEG and WebP has been answered for this picture, so that Save needn't ask again.
    pub(super) options_asked: bool,
    zoom_request: Option<bool>,
    centre_request: bool,
    /// The Grid, Symmetry or Choose Font requester that is open, and where it was drawn.
    pub(super) tool_box: Option<super::paint_tools_host::ToolBox>,
    pub(super) box_rect: Option<Rect>,
    /// The cell whose menu is open (Ctrl and the right button with the Paint cell colours tool), and where.
    pub(super) cell_menu: Option<(Pt, Pos2)>,
    /// A tile map's Tiles panel (see `paint_tiles_host`).
    pub(super) tiles_view: super::paint_tiles_host::TilesView,
    /// A LimAmp skin's Sheets panel and sheets, when the tab is a skin (see `paint_skin_host`).
    pub(super) skin: Option<Box<super::paint_skin_host::SkinEdit>>,
    /// The picture in a sound file's tags this tab is joined to: Save puts it back there.
    pub(super) tag_link: Option<super::sound_tags_host::TagLink>,
    /// The reference picture shown over or under the page (see `paint_reference_host`).
    pub(super) refs: super::paint_reference_host::RefState,
}

#[cfg(test)]
#[path = "paint_screen/speed_tests.rs"]
mod speed_tests;

pub(super) fn paint_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl PaintTab {
    /// The palette index of each pixel as shown (empty for a picture of colours).
    pub(super) fn shown_indices(&self) -> &[u8] {
        &self.flat.index
    }

    pub(super) fn new(editor: Editor) -> PaintTab {
        let flat = flatten::flatten_shown(&editor.page);
        PaintTab {
            editor,
            flat,
            texture: None,
            preview_texture: None,
            name: format!("paint-{}", paint_id()),
            hits: Vec::new(),
            views: Vec::new(),
            chrome: Vec::new(),
            area: Rect::NOTHING,
            gesture_view: 0,
            active: None,
            panning: false,
            scroll: 0.0,
            layer_drag: None,
            renaming: None,
            planes_open: None,
            middle_from: None,
            rename_focus: false,
            fill_box: false,
            dither_box: false,
            palette_sel: Vec::new(),
            palette_anchor: None,
            adjust_wanted: false,
            see_through: None,
            see_just_asked: false,
            opacity_edit: None,
            spacing_box: false,
            airbrush_box: false,
            bend_box: false,
            template: None,
            jpeg_quality: 90,
            webp: None,
            options_asked: false,
            zoom_request: None,
            centre_request: false,
            tool_box: None,
            box_rect: None,
            cell_menu: None,
            tiles_view: Default::default(),
            skin: None,
            tag_link: None,
            refs: Default::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn start_rename_for_test(&mut self, at: usize) {
        self.renaming = Some((at, self.editor.page.layers[at].props.name.clone()));
        self.rename_focus = true;
    }

    #[cfg(test)]
    pub(super) fn rename_text_for_test(&self) -> Option<String> {
        self.renaming.as_ref().map(|(_, t)| t.clone())
    }

    /// The screen position of a page pixel's middle in the main view, as last drawn.
    #[cfg(test)]
    pub(super) fn screen_of(&self, p: Pt) -> Pos2 {
        self.views.first().map_or(Pos2::ZERO, |v| v.centre_of(p))
    }

    /// The colour shown for a page pixel, as last drawn.
    #[cfg(test)]
    pub(super) fn shown_rgb(&self, x: usize, y: usize) -> [u8; 3] {
        self.flat.rgb[y * self.flat.width + x]
    }

    #[cfg(test)]
    pub(super) fn rect_of(&self, hit: Hit) -> Option<Rect> {
        self.hits.iter().find(|(h, _)| *h == hit).map(|(_, r)| *r)
    }

    pub(super) fn asked(&mut self, ask: Ask) {
        let view = &mut self.editor.view;
        match ask {
            Ask::Magnify => {
                view.magnify = match view.magnify {
                    Magnify::Off => Magnify::Picking,
                    _ => Magnify::Off,
                }
            }
            Ask::ZoomIn => self.zoom_request = Some(true),
            Ask::ZoomOut => self.zoom_request = Some(false),
            Ask::ShowPage => {
                view.show_page = true;
                view.fit = true;
            }
            Ask::CentreHere => self.centre_request = true,
            Ask::FillType => self.fill_box = !self.fill_box,
            Ask::Layers => view.layers_open = !view.layers_open,
            Ask::FontBox => self.open_box(super::paint_tools_host::BoxKind::Font),
            Ask::GridBox => self.open_box(super::paint_tools_host::BoxKind::Grid),
            Ask::SymmetryBox => self.open_box(super::paint_tools_host::BoxKind::Symmetry),
            Ask::Coords | Ask::NotYet => {}
        }
    }

    pub(super) fn colour_of(&self, ink: Ink) -> Color32 {
        // On a bitplane an ink is a bit: white for 1, black for 0.
        if self.editor.page.plane.is_some()
            && let Ink::Index(i) = ink
        {
            return if i & 1 == 1 { Color32::WHITE } else { Color32::BLACK };
        }
        let c = match ink {
            Ink::Index(i) => self.editor.page.ham_value_colour_if_values(i),
            Ink::Rgb(c) => c,
        };
        Color32::from_rgb(c[0], c[1], c[2])
    }

    /// The page's pixels in a rectangle, as the screen shows them (empty places on a chequerboard).
    fn image(&self, r: PRect) -> egui::ColorImage {
        let (w, h) = (r.width() as usize, r.height() as usize);
        let mut pixels = Vec::with_capacity(w * h);
        let transparent = if self.flat.index.is_empty() { None } else { self.editor.page.palette.transparent };
        for y in r.y0..r.y1 {
            let row = y as usize * self.flat.width + r.x0 as usize;
            let (rgb, alpha) = (&self.flat.rgb[row..row + w], &self.flat.alpha[row..row + w]);
            for (k, (c, &a)) in rgb.iter().zip(alpha).enumerate() {
                let a = if transparent.is_some() && transparent == Some(self.flat.index[row + k]) { 0 } else { a };
                // What is see-through stays clear here: the checkerboard is drawn under the picture on the screen, its
                // squares following the zoom.
                pixels.push(match a {
                    255 => Color32::from_rgb(c[0], c[1], c[2]),
                    0 => Color32::TRANSPARENT,
                    _ => Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a),
                });
            }
        }
        super::paint_masksel_host::tint(&self.editor.page, r, &mut pixels);
        egui::ColorImage::new([w, h], pixels)
    }

    /// Works out again the part of the page that changed and puts it in the texture.
    fn refresh(&mut self, ctx: &egui::Context) {
        let page = &self.editor.page;
        if self.flat.width != page.width || self.flat.height != page.height || self.flat.index.is_empty() != !page.is_indexed() {
            self.flat = flatten::flatten_shown(page);
            self.texture = None;
            self.editor.refresh_all();
        }
        if let Some(r) = self.editor.take_refresh() {
            let r = flatten::display_rect(&self.editor.page, r.intersect(self.editor.page.rect()));
            if r.is_empty() {
                return;
            }
            flatten::flatten_rect(&self.editor.page, &mut self.flat, r);
            let whole = r == self.editor.page.rect();
            let image = self.image(r);
            match &mut self.texture {
                Some(tex) if !whole => tex.set_partial([r.x0 as usize, r.y0 as usize], image, egui::TextureOptions::NEAREST),
                Some(tex) => tex.set(image, egui::TextureOptions::NEAREST),
                None => {
                    let full = self.editor.page.rect();
                    flatten::flatten_rect(&self.editor.page, &mut self.flat, full);
                    self.texture = Some(ctx.load_texture(self.name.clone(), self.image(full), egui::TextureOptions::NEAREST));
                }
            }
        } else if self.texture.is_none() {
            let full = self.editor.page.rect();
            self.texture = Some(ctx.load_texture(self.name.clone(), self.image(full), egui::TextureOptions::NEAREST));
        }
    }

    fn chrome_rects(&self, full: Rect) -> (Option<Rect>, Option<Rect>, Option<Rect>) {
        let v = &self.editor.view;
        let title = (!v.title_hidden && !v.show_page).then(|| Rect::from_min_size(full.min, vec2(full.width(), TITLE_HEIGHT)));
        let top = title.map_or(full.min.y, |t| t.max.y);
        let toolbox = (!v.toolbox_hidden && !v.show_page).then(|| Rect::from_min_max(pos2(full.max.x - TOOLBOX_WIDTH, top), full.max));
        let side = (toolbox.is_some() && (v.layers_open || v.history_open)).then(|| {
            let right = toolbox.map_or(full.max.x, |t| t.min.x);
            Rect::from_min_max(pos2(right - SIDE_WIDTH, top), pos2(right, full.max.y))
        });
        (title, toolbox, side)
    }

    /// Fits the page in the room that is left over, at the largest step of magnification that shows it all.
    fn fit(&mut self, room: Rect) {
        let page = &self.editor.page;
        let (w, h, a) = (page.width as f32, page.height as f32, page.aspect.max(0.1));
        let mut zoom = ZOOMS[0];
        for z in ZOOMS {
            if w * z * a <= room.width() - 8.0 && h * z <= room.height() - 8.0 {
                zoom = z;
            }
        }
        let v = &mut self.editor.view;
        v.zoom = zoom;
        v.pan = (room.center().x - self.area.min.x - w * zoom * a / 2.0, room.center().y - self.area.min.y - h * zoom / 2.0);
        v.fit = false;
    }

    fn views_for(&self, full: Rect, visible: Rect) -> Vec<Xf> {
        let v = &self.editor.view;
        let aspect = self.editor.page.aspect.max(0.1);
        let origin = pos2(full.min.x + v.pan.0, full.min.y + v.pan.1);
        let main = Xf { clip: full, origin, sx: v.zoom * aspect, sy: v.zoom };
        if v.magnify != Magnify::On {
            return vec![main];
        }
        let mid = visible.min.x + visible.width() / 2.0;
        let left = Xf { clip: Rect::from_min_max(full.min, pos2(mid, full.max.y)), ..main };
        let (msx, msy) = (v.mag_zoom * aspect, v.mag_zoom);
        let centre = pos2((mid + visible.max.x) / 2.0, visible.center().y);
        let right = Xf { clip: Rect::from_min_max(pos2(mid, full.min.y), full.max), origin: pos2(centre.x - (v.mag_centre.0 as f32 + 0.5) * msx, centre.y - (v.mag_centre.1 as f32 + 0.5) * msy), sx: msx, sy: msy };
        vec![left, right]
    }

    /// What the status bar says of the picture.
    pub(super) fn status_words(&self) -> String {
        let page = &self.editor.page;
        let (w, h, n) = (page.width, page.height, page.palette.len());
        let zoom = self.editor.view.zoom;
        let layer = &page.layers[page.current].props.name;
        if let Some(name) = page.ham_name() {
            // A HAM picture: its kind and how far its HAM result is from the colours as painted (or, editing the
            // values, which view this is).
            let note = match page.ham_error() {
                Some(e) => {
                    let e = format!("{e:.3}");
                    crate::i18n::tf!("error {e}")
                }
                None => crate::i18n::tr("editing the HAM values").to_string(),
            };
            return crate::i18n::tf!("{w} \u{D7} {h}  \u{B7}  {name}, {note}  \u{B7}  zoom {zoom}\u{D7}  \u{B7}  layer: {layer}");
        }
        if page.format.kind == crate::paint::format::Kind::TrueColour {
            let bits = if page.format.depth == 5 { 16 } else { 24 };
            return crate::i18n::tf!("{w} \u{D7} {h}  \u{B7}  {bits}-bit colour  \u{B7}  zoom {zoom}\u{D7}  \u{B7}  layer: {layer}");
        }
        crate::i18n::tf!("{w} \u{D7} {h}  \u{B7}  {n} colours  \u{B7}  zoom {zoom}\u{D7}  \u{B7}  layer: {layer}")
    }

    // ---------- Drawing ----------

    /// Draws the tab in the room the document has and handles the pointer. `coords`, `origin_ul` and `be_square` are
    /// Paint's Prefs. Returns whether anything needs the window drawn again soon.
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, prefs: &PaintPrefs, input_on: bool) {
        let ctx = ui.ctx().clone();
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        self.editor.be_square = prefs.be_square;
        self.editor.aids.turn_live = prefs.turn_ellipse;
        self.hits.clear();
        self.chrome.clear();
        let (title, toolbox, side) = self.chrome_rects(full);
        let tiles = self.tiles_rect(full, toolbox, side).or_else(|| self.skin_rect(full, toolbox, side));
        for r in [title, toolbox, side, tiles].into_iter().flatten() {
            self.chrome.push(r);
        }
        let visible = {
            let top = title.map_or(full.min.y, |t| t.max.y);
            // A tile map's page fits beside its Tiles panel.
            let right = tiles.or(toolbox).map_or(full.max.x, |t| t.min.x);
            Rect::from_min_max(pos2(full.min.x, top), pos2(right, full.max.y))
        };
        // A tile open on its own has the button back to the map over the top of the canvas, and fits below it.
        let close_tile = self.tile_close_rect(visible);
        self.chrome.extend(close_tile);
        // A page shown whole takes the whole screen.
        let mut room = if self.editor.view.show_page { full } else { visible };
        if let Some(c) = close_tile {
            room.min.y = c.max.y + 8.0;
        }
        self.area = full;
        if self.editor.view.fit {
            self.fit(room);
        }
        self.refresh(&ctx);
        self.handle_zoom_requests(full, visible);
        self.views = self.views_for(full, visible);
        if input_on {
            self.pointer(ui, full);
        }
        // The airbrush keeps spraying while the button is held still.
        if self.active.is_some() && self.editor.tool == Tool::Airbrush {
            self.editor.tick();
        }
        self.views = self.views_for(full, visible);
        // A tile map shows what a stroke makes of its characters' colours as it's painted.
        if self.editor.page.tile_preview() {
            self.editor.refresh_all();
        }
        self.keep_pens();
        self.sync_tile_view();
        self.editor.snap = ((6.0 / self.views.first().map_or(1.0, |v| v.sx)).round() as i32).max(1);
        self.refresh(&ctx);
        self.paint_page(ui, full, visible);
        self.tile_overlay(ui, full);
        self.skin_overlay(ui, full);
        self.reference_overlay(ui, full);
        self.tile_close_button(ui, close_tile);
        if let Some(t) = title {
            self.paint_title(ui, t, prefs);
        }
        if let Some(t) = toolbox {
            self.paint_toolbox(ui, t);
        }
        if let Some(s) = side {
            self.paint_side(ui, s);
        }
        if let Some(r) = tiles {
            if self.skin.is_some() {
                self.skin_panel(ui, r);
            } else {
                self.tiles_panel(ui, r);
            }
        }
        self.tile_export_window(&ctx);
        self.tile_set_window(&ctx);
        self.tool_boxes(&ctx);
        self.cell_menu_window(&ctx);
        self.brush_boxes(&ctx);
        self.dither_boxes(&ctx);
        self.reference_window(&ctx);
        if self.editor.busy() || self.active.is_some() {
            ctx.request_repaint();
        }
    }

    fn handle_zoom_requests(&mut self, full: Rect, visible: Rect) {
        if let Some(up) = self.zoom_request.take() {
            if self.editor.view.magnify == Magnify::On {
                self.editor.view.mag_step(up);
            } else {
                self.zoom_about(visible.center(), up, full);
            }
        }
        if std::mem::take(&mut self.centre_request) {
            let p = self.editor.pointer;
            if self.editor.view.magnify == Magnify::On {
                self.editor.view.mag_centre = p;
            } else {
                let aspect = self.editor.page.aspect.max(0.1);
                let z = self.editor.view.zoom;
                let c = visible.center();
                self.editor.view.pan = (c.x - full.min.x - (p.0 as f32 + 0.5) * z * aspect, c.y - full.min.y - (p.1 as f32 + 0.5) * z);
            }
        }
    }

    /// One step of magnification, keeping what is under `at` where it is.
    fn zoom_about(&mut self, at: Pos2, up: bool, full: Rect) {
        let aspect = self.editor.page.aspect.max(0.1);
        let view = &self.editor.view;
        let (u, v) = ((at.x - full.min.x - view.pan.0) / (view.zoom * aspect), (at.y - full.min.y - view.pan.1) / view.zoom);
        self.editor.view.zoom_step(up);
        let z = self.editor.view.zoom;
        self.editor.view.pan = (at.x - full.min.x - u * z * aspect, at.y - full.min.y - v * z);
    }

    fn over_chrome(&self, p: Pos2) -> bool {
        self.chrome.iter().any(|r| r.contains(p)) || self.box_rect.is_some_and(|r| r.contains(p))
    }

    fn mods(i: &egui::InputState) -> Mods {
        Mods { shift: i.modifiers.shift, ctrl: i.modifiers.command, alt: i.modifiers.alt }
    }

    /// The pointer on the page: presses, drags and releases for the tool, panning and zooming.
    fn pointer(&mut self, ui: &mut egui::Ui, full: Rect) {
        let wants_text = ui.ctx().egui_wants_keyboard_input();
        let (pos, down, pressed, released, middle, space, delta, scroll, mods, middle_edges) = ui.input(|i| {
            use egui::PointerButton::{Middle, Primary, Secondary};
            (
                i.pointer.latest_pos(),
                [i.pointer.button_down(Primary), i.pointer.button_down(Secondary)],
                [i.pointer.button_pressed(Primary), i.pointer.button_pressed(Secondary)],
                [i.pointer.button_released(Primary), i.pointer.button_released(Secondary)],
                i.pointer.button_down(Middle),
                i.key_down(egui::Key::Space),
                i.pointer.delta(),
                i.smooth_scroll_delta.y,
                Self::mods(i),
                [i.pointer.button_pressed(Middle), i.pointer.button_released(Middle)],
            )
        });
        let layer = ui.layer_id();
        let hover = pos.filter(|p| full.contains(*p) && !self.over_chrome(*p) && !wants_text && page_on_top(ui.ctx(), layer, *p));
        let view_at = |views: &[Xf], p: Pos2| views.iter().position(|v| v.clip.contains(p)).unwrap_or(0);
        if let Some(p) = hover
            && !self.editor.busy()
        {
            let v = view_at(&self.views, p);
            self.editor.pointer = self.views[v].page_pt(p);
        }
        // A middle click, with any tool, picks the colour under it: the foreground (the background with Ctrl), from the
        // current layer (what is seen with Shift), and nothing else changes. A middle drag pans, below.
        if middle_edges[0] && hover.is_some() {
            self.middle_from = pos.map(|p| (p, false));
        }
        if let (Some((from, moved)), Some(p)) = (&mut self.middle_from, pos)
            && (p - *from).length() > 3.0
        {
            *moved = true;
        }
        if middle_edges[1]
            && let Some((_, moved)) = self.middle_from.take()
            && !moved
            && let Some(p) = pos
            && self.views.iter().any(|v| v.clip.contains(p))
        {
            let v = view_at(&self.views, p);
            let pt = self.views[v].page_pt(p);
            self.editor.pick(pt, if mods.ctrl { Pen::Right } else { Pen::Left }, mods.shift);
        }
        // Panning: Space and a drag, or the middle button, when nothing is being drawn.
        let pan_now = (space || middle) && (down[0] || middle) && !self.editor.busy() && !self.editor.text_editing();
        if pan_now && (hover.is_some() || self.panning) {
            self.panning = true;
            let v = &mut self.editor.view;
            if v.magnify == Magnify::On && pos.is_some_and(|p| self.views.get(1).is_some_and(|r| r.clip.contains(p))) {
                let aspect = self.editor.page.aspect.max(0.1);
                let (dx, dy) = (delta.x / (v.mag_zoom * aspect), delta.y / v.mag_zoom);
                v.mag_centre = (v.mag_centre.0 - dx.round() as i32, v.mag_centre.1 - dy.round() as i32);
            } else {
                v.pan = (v.pan.0 + delta.x, v.pan.1 + delta.y);
            }
            return;
        }
        self.panning = false;
        // The wheel zooms at the pointer.
        if let Some(p) = hover
            && scroll != 0.0
        {
            self.scroll += scroll;
            while self.scroll.abs() >= 30.0 {
                let up = self.scroll > 0.0;
                self.scroll -= 30.0 * self.scroll.signum();
                if self.editor.view.magnify == Magnify::On && self.views.get(1).is_some_and(|r| r.clip.contains(p)) {
                    self.editor.view.mag_step(up);
                } else {
                    self.zoom_about(p, up, full);
                }
                self.views = self.views_for(full, Rect::from_min_max(full.min, pos2(full.max.x - if self.editor.view.toolbox_hidden { 0.0 } else { TOOLBOX_WIDTH }, full.max.y)));
            }
        }
        // A tile map's map tool, when one is in hand, takes the buttons.
        let at = |p: Pos2| self.views[view_at(&self.views, p)].page_pt(p);
        let (tile_at, tile_pointer) = (hover.map(at), pos.map(at));
        if self.tile_pointer(tile_at, tile_pointer, pressed, down, self.active.is_some(), mods.alt) {
            return;
        }
        if self.skin_pointer(tile_pointer, pressed, mods.alt) {
            return;
        }
        if self.reference_pointer(hover, pos, pressed[0], down[0], mods.shift) {
            return;
        }
        // Presses.
        for (n, pen) in [Pen::Left, Pen::Right].into_iter().enumerate() {
            if pressed[n]
                && self.active.is_none()
                && let Some(p) = hover
            {
                let v = view_at(&self.views, p);
                let pt = self.views[v].page_pt(p);
                if self.editor.view.magnify == Magnify::Picking {
                    self.editor.view.mag_centre = pt;
                    self.editor.view.magnify = Magnify::On;
                    continue;
                }
                if self.cell_menu_press(pt, p, pen == Pen::Right, mods.ctrl) {
                    continue;
                }
                self.gesture_view = v;
                self.editor.press(pt, pen, mods);
                self.active = Some(pen);
            }
        }
        // Moving: with a button down, or with a polygon or curve waiting for its next click.
        if let Some(p) = pos {
            let waiting = matches!(self.editor.gesture, Gesture::Polygon { .. } | Gesture::Bend { .. } | Gesture::Turn { .. });
            if (self.active.is_some() || waiting) && (delta != Vec2::ZERO || mods != Mods::default()) {
                let v = self.gesture_view.min(self.views.len() - 1);
                let pt = self.views[v].page_pt(p);
                self.editor.drag(pt, mods);
            }
        }
        // Releases.
        if let Some(pen) = self.active {
            let n = if pen == Pen::Left { 0 } else { 1 };
            if released[n] || !down[n] {
                let pt = pos.map_or(self.editor.pointer, |p| self.views[self.gesture_view.min(self.views.len() - 1)].page_pt(p));
                self.editor.release(pt, mods);
                self.active = None;
            }
        }
    }

    fn paint_page(&mut self, ui: &mut egui::Ui, full: Rect, visible: Rect) {
        let painter = ui.painter_at(full);
        painter.rect_filled(full, 0.0, Color32::from_gray(52));
        let tex = self.texture.as_ref().map(|t| t.id());
        let (pw, ph) = (self.editor.page.width as f32, self.editor.page.height as f32);
        let see_through = self.has_see_through();
        let preview = self.editor.preview();
        let preview_image = (!preview.is_empty()).then(|| self.preview_image(&preview)).flatten();
        if let Some((_, image)) = &preview_image {
            match &mut self.preview_texture {
                Some(t) => t.set(image.clone(), egui::TextureOptions::NEAREST),
                None => self.preview_texture = Some(ui.ctx().load_texture(format!("{}-preview", self.name), image.clone(), egui::TextureOptions::NEAREST)),
            }
        }
        let ref_tex = self.reference_texture(ui.ctx());
        for (n, xf) in self.views.iter().enumerate() {
            let p = painter.with_clip_rect(xf.clip.intersect(full));
            let page = Rect::from_min_size(xf.origin, vec2(pw * xf.sx, ph * xf.sy));
            p.rect_filled(page.expand(1.0), 0.0, Color32::BLACK);
            if see_through {
                Self::paint_checkerboard(&p, page, xf);
            }
            self.reference_draw(ref_tex, &p, xf, page, true);
            if let Some(id) = tex {
                p.image(id, page, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            self.reference_draw(ref_tex, &p, xf, page, false);
            if let (Some((r, _)), Some(t)) = (&preview_image, &self.preview_texture) {
                let at = Rect::from_min_size(pos2(xf.origin.x + r.x0 as f32 * xf.sx, xf.origin.y + r.y0 as f32 * xf.sy), vec2(r.width() as f32 * xf.sx, r.height() as f32 * xf.sy));
                p.image(t.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            self.paint_aids(&p, xf);
            if n == 1 {
                painter.line_segment([pos2(xf.clip.min.x, full.min.y), pos2(xf.clip.min.x, full.max.y)], Stroke::new(2.0, Color32::WHITE));
            }
        }
        self.paint_brush_overlays(ui, full);
        self.paint_cursor(ui, full, visible);
    }

    /// Whether any pixel of what is shown is see-through.
    fn has_see_through(&self) -> bool {
        let transparent = if self.flat.index.is_empty() { None } else { self.editor.page.palette.transparent };
        self.flat.alpha.iter().any(|&a| a < 255) || transparent.is_some_and(|t| self.flat.index.contains(&t))
    }

    /// A grey checkerboard under the page, for what is see-through. Its squares are 8 screen pixels, or one picture
    /// pixel when the picture is zoomed in further than that, so they follow the zoom.
    fn paint_checkerboard(painter: &egui::Painter, page: Rect, xf: &Xf) {
        let tile = 8.0f32.max(xf.sx.max(xf.sy).floor());
        let visible = page.intersect(painter.clip_rect());
        if visible.width() <= 0.0 || visible.height() <= 0.0 {
            return;
        }
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(visible, Color32::from_gray(204));
        let (first_col, first_row) = (((visible.min.x - page.min.x) / tile).floor() as i32, ((visible.min.y - page.min.y) / tile).floor() as i32);
        let (cols, rows) = (((visible.max.x - page.min.x) / tile).ceil() as i32, ((visible.max.y - page.min.y) / tile).ceil() as i32);
        for row in first_row..rows {
            for col in first_col..cols {
                if (row + col) % 2 != 0 {
                    let r = Rect::from_min_size(pos2(page.min.x + col as f32 * tile, page.min.y + row as f32 * tile), vec2(tile, tile)).intersect(visible);
                    if r.width() > 0.0 && r.height() > 0.0 {
                        mesh.add_colored_rect(r, Color32::from_gray(153));
                    }
                }
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    /// Marching ants round a selection, the rubber band of a pick-up or a selection under way, and the handles of a
    /// free transform.
    fn paint_brush_overlays(&self, ui: &egui::Ui, full: Rect) {
        let phase = (ui.input(|i| i.time) * 6.0) as i32;
        if self.editor.selection.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        }
        let tool = self.editor.tool;
        for xf in &self.views {
            let painter = ui.painter_at(full).with_clip_rect(xf.clip.intersect(full));
            let to_screen = |x: f32, y: f32| pos2(xf.origin.x + (x + 0.5) * xf.sx, xf.origin.y + (y + 0.5) * xf.sy);
            let band = |points: &[Pos2], closed: bool| {
                let mut line: Vec<Pos2> = points.to_vec();
                if closed && let Some(first) = points.first() {
                    line.push(*first);
                }
                painter.add(egui::Shape::line(line.clone(), Stroke::new(3.0, Color32::BLACK)));
                painter.add(egui::Shape::dashed_line(&line, Stroke::new(1.5, Color32::WHITE), 5.0, 4.0));
            };
            if let Some(sel) = &self.editor.selection
                && sel.edges().len() <= 40_000
            {
                for &(x, y, side) in sel.edges() {
                    let r = xf.rect_of((x, y));
                    let (a, b) = match side {
                        0 => (r.left_top(), r.right_top()),
                        1 => (r.right_top(), r.right_bottom()),
                        2 => (r.left_bottom(), r.right_bottom()),
                        _ => (r.left_top(), r.left_bottom()),
                    };
                    painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
                    let along = if side % 2 == 0 { x } else { y };
                    if (along + phase).rem_euclid(4) < 2 {
                        painter.line_segment([a, b], Stroke::new(1.0, Color32::WHITE));
                    }
                }
            }
            // Where cells waiting to be pasted would go.
            if let Some(r) = self.editor.cell_paste_outline() {
                let r = xf.rect_of((r.x0, r.y0)).union(xf.rect_of((r.x1 - 1, r.y1 - 1)));
                band(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], true);
            }
            match (&self.editor.gesture, tool) {
                (Gesture::Drag { start, cur, .. }, Tool::PickBrush(false) | Tool::Select(SelectShape::Rectangle)) => {
                    let r = xf.rect_of(*start).union(xf.rect_of(*cur));
                    band(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], true);
                }
                (Gesture::Drag { start, cur, .. }, Tool::Select(SelectShape::Ellipse)) => {
                    let r = xf.rect_of(*start).union(xf.rect_of(*cur));
                    let ring: Vec<Pos2> = (0..64).map(|k| {
                        let t = std::f32::consts::TAU * k as f32 / 64.0;
                        r.center() + vec2(t.cos() * r.width() / 2.0, t.sin() * r.height() / 2.0)
                    }).collect();
                    band(&ring, true);
                }
                (Gesture::Polygon { corners, cur, .. }, Tool::PickBrush(true)) => {
                    let mut line: Vec<Pos2> = corners.iter().map(|c| to_screen(c.0 as f32, c.1 as f32)).collect();
                    line.push(to_screen(cur.0 as f32, cur.1 as f32));
                    band(&line, false);
                }
                (Gesture::Freehand { path, .. }, Tool::Select(SelectShape::Lasso)) => {
                    let line: Vec<Pos2> = path.iter().map(|c| to_screen(c.0 as f32, c.1 as f32)).collect();
                    band(&line, false);
                }
                _ => {}
            }
            if let Some(points) = self.editor.lasso_points() {
                super::paint_masksel_host::draw_lasso_points(points, &painter, &to_screen);
            }
            if let (Some(f), Some(handles)) = (&self.editor.float, self.editor.float_handles()) {
                let c = f.corners();
                let outline: Vec<Pos2> = [c[0], c[1], c[3], c[2]].iter().map(|p| to_screen(p.0, p.1)).collect();
                band(&outline, true);
                for (_, at) in handles {
                    let r = Rect::from_center_size(to_screen(at.0, at.1), vec2(7.0, 7.0));
                    painter.rect_filled(r, 0.0, Color32::WHITE);
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
                }
            }
        }
    }

    /// The Spacing, Airbrush and Bend boxes, while they are open.
    fn brush_boxes(&mut self, ctx: &egui::Context) {
        use crate::fit::Dialog;
        if self.spacing_box {
            let mut open = true;
            let (mut kind, mut n) = match self.editor.spacing {
                Spacing::Continuous => (0, 1),
                Spacing::Total(n) => (1, n),
                Spacing::Every(n) => (2, n),
                Spacing::Airbrush(n) => (3, n),
            };
            let before = kind;
            Dialog::new(tr("Spacing")).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(tr("How the brush is put along a line, a curve and the outline of a shape."));
                for (k, label) in [(1, tr("N Total: this many brushes along it")), (2, tr("Every Nth dot: a brush every this many pixels")), (3, tr("Airbrush: this many sprays at each pixel")), (0, tr("Continuous"))] {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut kind, k, label);
                        if k != 0 && kind == k {
                            ui.add(egui::DragValue::new(&mut n).range(1..=200));
                        }
                    });
                }
            });
            if kind != before {
                n = [1, 20, 8, 16][kind as usize];
            }
            self.editor.spacing = match kind {
                1 => Spacing::Total(n),
                2 => Spacing::Every(n),
                3 => Spacing::Airbrush(n),
                _ => Spacing::Continuous,
            };
            self.spacing_box = open;
        }
        if self.airbrush_box {
            let mut open = true;
            Dialog::new(tr("Airbrush")).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                egui::Grid::new("paint-airbrush").num_columns(2).show(ui, |ui| {
                    ui.label(tr("Size of the spray"));
                    ui.add(egui::DragValue::new(&mut self.editor.nozzle).range(1..=100));
                    ui.end_row();
                    ui.label(tr("Flow"));
                    ui.add(egui::DragValue::new(&mut self.editor.flow).range(1..=100));
                    ui.end_row();
                });
            });
            self.airbrush_box = open;
        }
        if self.bend_box {
            let mut open = true;
            Dialog::new(tr("Bend the brush")).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("By how many pixels"));
                    ui.add(egui::DragValue::new(&mut self.editor.bend).range(-100..=100));
                });
                ui.horizontal(|ui| {
                    if ui.button(tr("Bend up and down")).clicked() {
                        self.editor.brush_op(crate::paint::editor::BrushOp::BendColumns);
                    }
                    if ui.button(tr("Bend sideways")).clicked() {
                        self.editor.brush_op(crate::paint::editor::BrushOp::BendRows);
                    }
                });
            });
            self.bend_box = open;
        }
    }

    /// The pixels a gesture would paint, as a small picture of just their box.
    fn preview_image(&self, paint: &[(Vec<Pt>, Ink)]) -> Option<(PRect, egui::ColorImage)> {
        let page = self.editor.page.rect();
        let mut bounds: Option<PRect> = None;
        for (points, _) in paint {
            for &(x, y) in points {
                if page.contains(x, y) {
                    let r = PRect::new(x, y, x + 1, y + 1);
                    bounds = Some(bounds.map_or(r, |b| b.union(r)));
                }
            }
        }
        let b = bounds?;
        let (w, h) = (b.width() as usize, b.height() as usize);
        let mut pixels = vec![Color32::TRANSPARENT; w * h];
        for (points, ink) in paint {
            let c = self.colour_of(*ink);
            for &(x, y) in points {
                if page.contains(x, y) {
                    pixels[(y - b.y0) as usize * w + (x - b.x0) as usize] = c;
                }
            }
        }
        Some((b, egui::ColorImage::new([w, h], pixels)))
    }

    fn paint_cursor(&mut self, ui: &mut egui::Ui, full: Rect, visible: Rect) {
        let ctx = ui.ctx().clone();
        // Not under a box, menu or pop-up from anywhere else: there the pointer is the system's.
        let Some(p) = ctx.input(|i| i.pointer.latest_pos()).filter(|p| full.contains(*p) && !self.over_chrome(*p) && page_on_top(&ctx, ui.layer_id(), *p)) else { return };
        if ctx.egui_wants_keyboard_input() && !ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        if self.editor.view.arrow_cursor {
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::None);
        let painter = ui.painter_at(full);
        let dual = |a: Pos2, b: Pos2| {
            painter.line_segment([a + vec2(1.0, 1.0), b + vec2(1.0, 1.0)], Stroke::new(1.0, Color32::BLACK));
            painter.line_segment([a, b], Stroke::new(1.0, Color32::WHITE));
        };
        let tool = self.editor.tool;
        let big = matches!(tool, Tool::PickBrush(_) | Tool::Select(_) | Tool::Line | Tool::Curve | Tool::Rectangle(_) | Tool::Circle(_) | Tool::Ellipse(_) | Tool::Polygon(_)) || self.editor.view.magnify == Magnify::Picking;
        if self.editor.view.magnify == Magnify::Picking {
            // A rectangle the size of the magnified part.
            let v = &self.editor.view;
            let aspect = self.editor.page.aspect.max(0.1);
            let width = visible.width() / 2.0 / (v.mag_zoom * aspect) * v.zoom * aspect;
            let height = visible.height() / v.mag_zoom * v.zoom;
            painter.rect_stroke(Rect::from_center_size(p, vec2(width, height)), 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Middle);
            return;
        }
        match tool {
            Tool::Fill => {
                // A paint can, whose spout (its lowest point) is the place that fills.
                let pts = vec![p + vec2(-7.0, -10.0), p + vec2(3.0, -10.0), p + vec2(1.0, 0.0), p + vec2(-5.0, 0.0)];
                painter.add(egui::Shape::convex_polygon(pts, Color32::from_gray(230), Stroke::new(1.0, Color32::BLACK)));
                painter.line_segment([p + vec2(0.0, 0.0), p + vec2(0.0, 3.0)], Stroke::new(1.5, Color32::BLACK));
            }
            Tool::Eyedropper => {
                dual(p, p + vec2(8.0, -8.0));
                painter.circle_filled(p + vec2(9.0, -9.0), 3.0, Color32::WHITE);
                painter.circle_stroke(p + vec2(9.0, -9.0), 3.0, Stroke::new(1.0, Color32::BLACK));
            }
            _ if big => {
                dual(pos2(full.min.x, p.y), pos2(full.max.x, p.y));
                dual(pos2(p.x, full.min.y), pos2(p.x, full.max.y));
            }
            _ => {
                for (a, b) in [(vec2(-9.0, 0.0), vec2(-3.0, 0.0)), (vec2(3.0, 0.0), vec2(9.0, 0.0)), (vec2(0.0, -9.0), vec2(0.0, -3.0)), (vec2(0.0, 3.0), vec2(0.0, 9.0))] {
                    dual(p + a, p + b);
                }
            }
        }
        // The brush's own dot in the middle of a freehand cursor.
        if (matches!(tool, Tool::Dotted | Tool::Continuous | Tool::FilledFreehand(_)) || self.editor.sizing)
            && let Some(xf) = self.views.iter().find(|v| v.clip.contains(p))
        {
            let pt = xf.page_pt(p);
            let brush = self.editor.brush();
            let (x0, y0) = (pt.0 - brush.handle.0, pt.1 - brush.handle.1);
            let page = &self.editor.page;
            let unit = page.tile_map().map_or(1, |tm| tm.pixel_width_at(page.current, pt.0, pt.1));
            let r = xf.brush_rect((x0, y0), (brush.width, brush.height), unit);
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_white_alpha(200)), StrokeKind::Outside);
        }
        if self.editor.sizing {
            painter.text(p + vec2(12.0, 10.0), Align2::LEFT_TOP, tr("SIZE"), FontId::monospace(13.0), Color32::WHITE);
        }
    }

    fn paint_title(&mut self, ui: &mut egui::Ui, rect: Rect, prefs: &PaintPrefs) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(215));
        let font = FontId::monospace(13.0);
        // The mode, or that the cells' colours are being painted while that tool is in hand.
        let mode = match self.editor.mode {
            _ if self.editor.tool == Tool::CellColours => self.editor.cell_tool_note(),
            PaintMode::Matte => tr("Matte").to_string(),
            PaintMode::Color => tr("Color").to_string(),
            PaintMode::Replace => tr("Replace").to_string(),
        };
        painter.text(rect.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("{}  {mode}", tr("Limonite Paint")), font.clone(), Color32::WHITE);
        // The letters of the aids that are on, and the angle of an ellipse being turned.
        let mut shown = String::new();
        for (on, letter) in [(self.editor.aids.grid.on, "G"), (self.editor.aids.symmetry.on, "S")] {
            if on {
                shown.push_str(letter);
                shown.push(' ');
            }
        }
        if let Some(angle) = self.editor.turning() {
            shown.push_str(&format!("{angle}\u{B0}"));
        }
        if !shown.is_empty() {
            painter.text(rect.center(), Align2::CENTER_CENTER, shown, font.clone(), Color32::WHITE);
        }
        let page = &self.editor.page;
        // Deluxe Paint keeps letters for the modes that are on in the middle of the Title Bar; none of those modes are
        // here yet. (A letter L stood there for 'has layers', which no Deluxe Paint mode says, so it is gone.)
        if prefs.coords {
            let p = self.editor.pointer;
            let height = page.height as i32;
            let text = match self.editor.origin {
                Some(o) => {
                    let dy = if prefs.origin_ul { p.1 - o.1 } else { o.1 - p.1 };
                    format!("{:+}, {:+}", p.0 - o.0, dy)
                }
                None => format!("{}, {}", p.0, if prefs.origin_ul { p.1 } else { height - 1 - p.1 }),
            };
            // On a Spectrum screen, where the pixel is kept, as a program would find it.
            let text = match self.editor.zx_status(p) {
                Some(zx) => format!("{zx}   {text}"),
                None => text,
            };
            painter.text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, text, font, Color32::WHITE);
        }
    }

    // ---------- The Toolbox ----------

    pub(super) fn face(ui: &egui::Ui, rect: Rect, on: bool, hot: bool, enabled: bool) {
        let painter = ui.painter();
        let face = if on {
            Color32::from_gray(30)
        } else if hot && enabled {
            Color32::from_gray(205)
        } else if enabled {
            Color32::from_gray(176)
        } else {
            Color32::from_gray(120)
        };
        painter.rect_filled(rect, 0.0, face);
        let (light, dark) = if on { (Color32::from_gray(80), Color32::from_gray(10)) } else { (Color32::WHITE, Color32::from_gray(60)) };
        painter.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, light));
        painter.line_segment([rect.left_top(), rect.left_bottom()], Stroke::new(1.0, light));
        painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, dark));
        painter.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, dark));
    }

    fn icon_at(ui: &egui::Ui, rect: Rect, icon: Icon, tint: Color32) {
        let id = egui::Id::unique("paint-icon-strip");
        let ctx = ui.ctx();
        let tex = match ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
            Some(t) => t,
            None => {
                let t = ctx.load_texture("paint-icons", icons::strip(), egui::TextureOptions::NEAREST);
                ctx.data_mut(|d| d.insert_temp(id, t.clone()));
                t
            }
        };
        let (a, b) = icons::span(icon);
        let size = vec2(icons::W as f32 * 2.0, icons::H as f32 * 2.0);
        let at = Rect::from_center_size(rect.center(), size);
        ui.painter().image(tex.id(), at, Rect::from_min_max(pos2(a, 0.0), pos2(b, 1.0)), tint);
    }

    fn paint_toolbox(&mut self, ui: &mut egui::Ui, tb: Rect) {
        let painter = ui.painter_at(tb);
        painter.rect_filled(tb, 0.0, Color32::from_gray(96));
        painter.line_segment([tb.left_top(), tb.left_bottom()], Stroke::new(1.0, Color32::BLACK));
        let x0 = tb.min.x + 2.0;
        let mut y = tb.min.y + 3.0;
        // The ten built-in brushes, in three rows.
        let (cw, ch) = ((TOOLBOX_WIDTH - 4.0) / 4.0, 15.0);
        for (k, (shape, start)) in BUILT_IN.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(x0 + (k % 4) as f32 * cw, y + (k / 4) as f32 * ch), vec2(cw, ch));
            let id = ui.scope_id().with(("paint-brush", k));
            let r = ui.interact(rect, id, Sense::click());
            let on = self.editor.brush_index == k;
            Self::face(ui, rect, on, r.hovered(), true);
            let ink = if on { Color32::WHITE } else { Color32::BLACK };
            let size = if on { self.editor.brush_size } else { *start };
            let d = (size as f32).clamp(1.0, 10.0);
            let c = rect.center();
            let p = ui.painter();
            match shape {
                crate::paint::editor::BrushShape::Round => {
                    p.circle_filled(c, d / 2.0 + 0.5, ink);
                }
                crate::paint::editor::BrushShape::Square => {
                    p.rect_filled(Rect::from_center_size(c, vec2(d + 1.0, d + 1.0).min(vec2(cw - 2.0, ch - 2.0))), 0.0, ink);
                }
                crate::paint::editor::BrushShape::Dots3 => {
                    for o in [vec2(-4.0, 3.0), vec2(0.0, -3.0), vec2(4.0, 3.0)] {
                        p.rect_filled(Rect::from_center_size(c + o, vec2(2.0, 2.0)), 0.0, ink);
                    }
                }
                crate::paint::editor::BrushShape::Dots5 => {
                    for o in [vec2(-4.0, -3.0), vec2(4.0, -3.0), vec2(0.0, 0.0), vec2(-4.0, 3.0), vec2(4.0, 3.0)] {
                        p.rect_filled(Rect::from_center_size(c + o, vec2(2.0, 2.0)), 0.0, ink);
                    }
                }
            }
            self.hits.push((Hit::Brush(k), rect));
            if r.clicked() {
                self.editor.select_brush(k);
            }
            if r.secondary_clicked() {
                // SIZE: drag on the page to set it.
                self.editor.select_brush(k);
                self.editor.brush_size = self.editor.brush_size.max(1);
                self.editor.sizing = true;
            }
            r.on_hover_text(tr("A built-in brush; right-click, then drag on the page to set its size (- and = change it)"));
        }
        y += 3.0 * ch + 4.0;
        let (bw, bh) = ((TOOLBOX_WIDTH - 4.0) / 2.0, 26.0);
        let alt = ui.input(|i| i.modifiers.alt);
        for (row, (a, b)) in ROWS.iter().enumerate() {
            for (col, slot) in [*a, *b].into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(x0 + col as f32 * bw, y + row as f32 * bh), vec2(bw, bh));
                self.slot_button(ui, slot, rect, alt);
            }
        }
        y += ROWS.len() as f32 * bh + 4.0;
        // The Color Indicator: the background behind, the foreground small in front.
        let ind = Rect::from_min_size(pos2(x0, y), vec2(TOOLBOX_WIDTH - 4.0, 30.0));
        let r = ui.interact(ind, ui.scope_id().with("paint-indicator"), Sense::click());
        let (bgc, fgc) = (self.colour_of(self.editor.ink(Pen::Right)), self.colour_of(self.editor.ink(Pen::Left)));
        let painter = ui.painter();
        painter.rect_filled(ind, 0.0, Color32::BLACK);
        painter.rect_filled(Rect::from_min_max(ind.min + vec2(14.0, 6.0), ind.max - vec2(1.0, 1.0)), 0.0, bgc);
        painter.rect_filled(Rect::from_min_size(ind.min + vec2(1.0, 1.0), vec2(ind.width() * 0.5, 17.0)), 0.0, fgc);
        painter.rect_stroke(Rect::from_min_size(ind.min + vec2(1.0, 1.0), vec2(ind.width() * 0.5, 17.0)), 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        self.hits.push((Hit::Indicator, ind));
        if r.clicked() {
            self.editor.pick_colour_cursor();
        }
        r.on_hover_text(tr("Foreground (left button) and background (right button) colours; click, then click the page to pick one (,). A middle-button click on the page picks the foreground at once, with Ctrl the background, with Shift from what is seen"));
        y += 34.0;
        y += self.dither_row(ui, x0, y, TOOLBOX_WIDTH - 4.0);
        // Where any colour can be painted (HAM in colour, true colour): a colour box for the foreground or background,
        // and the colours chosen lately.
        if self.editor.free_colours() {
            let width = TOOLBOX_WIDTH - 4.0;
            let button = Rect::from_min_size(pos2(x0, y), vec2(width, 18.0));
            let r = ui.put(button, egui::Button::new(egui::RichText::new(tr("Colour\u{2026}")).small()));
            if r.clicked() {
                self.open_free_colour_box(Pen::Left);
            }
            if r.secondary_clicked() {
                self.open_free_colour_box(Pen::Right);
            }
            r.on_hover_text(tr("Any colour for the foreground (left-click) or background (right-click), not only the palette's; the picture shows what the machine makes of it"));
            y += 20.0;
            let recent = self.editor.recent_rgb.clone();
            if !recent.is_empty() {
                let cell = width / 8.0;
                for (k, c) in recent.iter().take(16).enumerate() {
                    let rect = Rect::from_min_size(pos2(x0 + (k % 8) as f32 * cell, y + (k / 8) as f32 * 11.0), vec2(cell - 1.0, 10.0));
                    let r = ui.interact(rect, ui.scope_id().with(("paint-recent", k)), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
                    if self.editor.fg_rgb == Some(*c) {
                        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
                    }
                    if r.clicked() {
                        self.editor.set_rgb(Pen::Left, *c);
                    }
                    if r.secondary_clicked() {
                        self.editor.set_rgb(Pen::Right, *c);
                    }
                    let hex = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
                    r.on_hover_text(crate::i18n::tf!("{hex}: left-click for the foreground, right-click for the background"));
                }
                y += (recent.len().min(16).div_ceil(8)) as f32 * 11.0 + 3.0;
            }
        }
        // The palette: two columns of colours, in a scrolling strip when there are many.
        let pal = Rect::from_min_max(pos2(x0, y), pos2(tb.max.x - 2.0, tb.max.y - 2.0));
        if self.editor.page.plane.is_some() {
            self.plane_strip(ui, pal);
            return;
        }
        // A tile map painted with pens: the pens, not colours.
        if self.editor.page.tile_map().is_some_and(|t| t.pens) {
            self.pen_strip(ui, pal);
            return;
        }
        if pal.height() > 12.0 {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pal).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(pal.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical().id_salt("paint-palette").auto_shrink([false, false]).show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let page = &self.editor.page;
                let n = page.palette.len();
                // Editing HAM values, the palette is the base colours and then rows of "change this channel to level
                // n" (red, green, blue), four to a line; otherwise it is the colours, two to a line.
                let sections: Vec<Vec<u8>> = match page.ham_bits().filter(|_| page.ham_values_mode()) {
                    Some(bits) => {
                        let levels = 1usize << bits;
                        let mut v = vec![(0..n).map(|i| i as u8).collect::<Vec<u8>>()];
                        for control in [2u8, 3, 1] {
                            v.push((0..levels).map(|l| (control << bits) | l as u8).collect());
                        }
                        v
                    }
                    None => match page.format.cells.and_then(|r| r.banks) {
                        // A machine with palette banks shows each bank as a row of its own.
                        Some((count, size)) => crate::paint::banks::sections(count, size, n),
                        None => vec![(0..n).map(|i| i as u8).collect()],
                    },
                };
                let cols = if sections.len() > 1 { sections[0].len().clamp(2, 4) } else { 2 };
                let mut change = None;
                let cell = vec2((pal.width() - 8.0) / cols as f32, if cols > 2 { 10.0 } else { 12.0 });
                for (section, entries) in sections.iter().enumerate() {
                    if section > 0 {
                        ui.add_space(4.0);
                    }
                    for line in entries.chunks(cols) {
                        ui.horizontal(|ui| {
                            for &i in line {
                                let (rect, r) = ui.allocate_exact_size(cell, Sense::click());
                                let c = self.colour_of(Ink::Index(i));
                                ui.painter().rect_filled(rect, 0.0, c);
                                if self.editor.fg == i {
                                    ui.painter().rect_stroke(rect, 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
                                    ui.painter().rect_stroke(rect.shrink(2.0), 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
                                }
                                if self.editor.bg == i {
                                    let m = Rect::from_min_size(rect.right_top() + vec2(-6.0, 1.0), vec2(5.0, 5.0));
                                    ui.painter().rect_filled(m, 0.0, Color32::BLACK);
                                    ui.painter().rect_stroke(m, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
                                }
                                self.hits.push((Hit::Swatch(i), rect));
                                if self.palette_sel.contains(&i) {
                                    super::paint_palette_host::mark_chosen(ui.painter(), rect);
                                }
                                let keys = ui.input(|k| k.modifiers);
                                if r.clicked() && (keys.shift || keys.command || keys.ctrl) && usize::from(i) < n {
                                    // Several colours at once: Shift for a run, Ctrl for one more or one fewer.
                                    super::paint_palette_host::choose_swatch(&mut self.palette_sel, &mut self.palette_anchor, i, keys.shift, keys.command || keys.ctrl, self.editor.fg);
                                    self.adjust_wanted = self.palette_sel.len() >= 2;
                                } else if r.clicked() {
                                    self.palette_sel.clear();
                                    self.palette_anchor = None;
                                    self.editor.set_colour(Pen::Left, i);
                                }
                                if r.secondary_clicked() {
                                    self.editor.set_colour(Pen::Right, i);
                                }
                                if r.double_clicked() && usize::from(i) < n {
                                    change = Some(i);
                                }
                                if sections.len() > 1 && usize::from(i) >= n {
                                    let (channel, level) = (match i >> self.editor.page.ham_bits().unwrap_or(4) { 2 => tr("red"), 3 => tr("green"), _ => tr("blue") }, i & ((1u16 << self.editor.page.ham_bits().unwrap_or(4)) - 1) as u8);
                                    r.on_hover_text(crate::i18n::tf!("Value {i}: change {channel} to level {level}; left-click for the foreground, right-click for the background"));
                                } else {
                                    r.on_hover_text(crate::i18n::tf!("Colour {i}: left-click for the foreground, right-click for the background, double-click to change it; Shift-click or Ctrl-click to choose several"));
                                }
                            }
                        });
                    }
                }
                if let Some(i) = change {
                    self.open_colour_box(i);
                }
            });
        }
    }

    fn slot_button(&mut self, ui: &mut egui::Ui, slot: Slot, rect: Rect, alt: bool) {
        // Editing HAM values only the exact tools work: what mixes colours is greyed.
        let exact_only = self.editor.page.ham_values_mode() && matches!(slot, Slot::Airbrush | Slot::Text);
        let enabled = slot.built() && !exact_only;
        let r = ui.interact(rect, ui.scope_id().with(("paint-slot", slot as u8)), Sense::click());
        let tool = self.editor.tool;
        let on = match slot {
            Slot::Magnify => self.editor.view.magnify != Magnify::Off,
            Slot::Grid => self.editor.aids.grid.on,
            Slot::Symmetry => self.editor.aids.symmetry.on,
            _ => slot.chosen(tool),
        };
        Self::face(ui, rect, on, r.hovered(), enabled);
        Self::icon_at(
            ui,
            rect,
            slot.icon_now(tool),
            if on {
                Color32::WHITE
            } else if enabled {
                Color32::BLACK
            } else {
                Color32::from_gray(150)
            },
        );
        if slot.halves() && slot.stage(tool).is_none() {
            // The diagonal, while the button isn't chosen: the two halves are the two ways to draw the shape.
            ui.painter().line_segment([rect.right_top() + vec2(-2.0, 2.0), rect.left_bottom() + vec2(2.0, -2.0)], Stroke::new(1.0, if on { Color32::from_gray(200) } else { Color32::from_gray(90) }));
        }
        self.hits.push((Hit::Slot(slot), rect));
        if slot == Slot::BrushSelector {
            // Its right-click chooses what the button picks up or selects.
            let mut chosen: Option<Tool> = None;
            let mut contiguous = self.editor.wand_contiguous;
            let mut tolerance = self.editor.select_aids.wand_tolerance;
            crate::fit::context_menu(&r, |ui| {
                for (label, tool) in [
                    (tr("Pick up a brush: rectangle"), Tool::PickBrush(false)),
                    (tr("Pick up a brush: polygon"), Tool::PickBrush(true)),
                    (tr("Select: rectangle"), Tool::Select(SelectShape::Rectangle)),
                    (tr("Select: ellipse"), Tool::Select(SelectShape::Ellipse)),
                    (tr("Select: lasso"), Tool::Select(SelectShape::Lasso)),
                    (tr("Select: magic wand"), Tool::Select(SelectShape::Wand)),
                ] {
                    if ui.selectable_label(self.editor.tool == tool, label).clicked() {
                        chosen = Some(tool);
                        ui.close();
                    }
                }
                ui.separator();
                ui.checkbox(&mut contiguous, tr("The wand takes only joined pixels"));
                ui.add(egui::Slider::new(&mut tolerance, 0..=100).text(tr("Wand tolerance")));
            });
            self.editor.wand_contiguous = contiguous;
            self.editor.select_aids.wand_tolerance = tolerance;
            if let Some(t) = chosen {
                self.editor.select_tool(t);
            }
        }
        if !enabled {
            r.on_hover_text(slot.hover(tool));
            return;
        }
        let filled = r.interact_pointer_pos().or(r.hover_pos()).is_some_and(|p| (p.x - rect.min.x) / rect.width() + (p.y - rect.min.y) / rect.height() >= 1.0);
        if r.clicked() || r.secondary_clicked() {
            let secondary = r.secondary_clicked();
            self.click_slot(slot, filled, alt, secondary);
        }
        // A double-click on dotted freehand goes over to freehand drawn as a joined-up line.
        if matches!(slot, Slot::Dotted) && r.double_clicked() {
            self.editor.select_tool(Tool::Continuous);
        }
        r.on_hover_text(slot.hover(tool));
    }

    /// A click on a button of the Toolbox: a tool is chosen (a split button goes round its outline, filled and
    /// filled-and-outlined versions), a switch turned, or an action done. `filled` says which half a right-click
    /// landed on.
    pub(super) fn click_slot(&mut self, slot: Slot, filled: bool, alt: bool, secondary: bool) {
        match slot {
            Slot::Magnify => self.asked(Ask::Magnify),
            Slot::Zoom => self.asked(if secondary { Ask::ZoomOut } else { Ask::ZoomIn }),
            Slot::Undo => {
                self.editor.undo_toggle();
            }
            Slot::Clear => {
                self.editor.clear();
            }
            Slot::Fill if secondary => self.fill_box = !self.fill_box,
            Slot::Grid if secondary => self.asked(Ask::GridBox),
            Slot::Grid => self.editor.toggle_grid(),
            Slot::Symmetry if secondary => self.asked(Ask::SymmetryBox),
            Slot::Symmetry => self.editor.toggle_symmetry(),
            Slot::Text if secondary => self.asked(Ask::FontBox),
            // The Brush Selector: a second click chooses the polygon, a third the rectangle again.
            Slot::BrushSelector if !secondary => {
                let tool = if matches!(self.editor.tool, Tool::PickBrush(false)) { Tool::PickBrush(true) } else { Tool::PickBrush(false) };
                self.editor.select_tool(tool);
            }
            Slot::Airbrush if secondary => self.airbrush_box = !self.airbrush_box,
            Slot::Line | Slot::Curve if secondary => self.spacing_box = !self.spacing_box,
            other => {
                if !secondary && other.halves() {
                    // Alt chooses filled and outlined straight away, as it always did.
                    let style = if alt { Style::Both } else { other.next_stage(self.editor.tool) };
                    if let Some(tool) = other.tool_in(style) {
                        self.editor.select_tool(tool);
                    }
                } else if let Some(tool) = other.tool(filled, alt)
                    && !secondary
                {
                    self.editor.select_tool(tool);
                } else if secondary && other.halves() && filled {
                    // Its Fill Type, which in this version only chooses what a fill takes.
                    self.fill_box = true;
                } else if secondary && other.halves() && !filled {
                    self.spacing_box = true;
                }
            }
        }
    }

    // ---------- The panels beside the Toolbox ----------

    fn paint_side(&mut self, ui: &mut egui::Ui, side: Rect) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(side).layout(egui::Layout::top_down(egui::Align::Min)));
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(6)).stroke(Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
        let (layers, history) = (self.editor.view.layers_open, self.editor.view.history_open);
        frame.show(&mut child, |ui| {
            ui.set_min_size(side.size() - vec2(14.0, 14.0));
            ui.set_max_size(side.size() - vec2(14.0, 14.0));
            if layers {
                self.layers_panel(ui, if history { (side.height() * 0.55).max(180.0) } else { side.height() - 20.0 });
            }
            if layers && history {
                ui.separator();
            }
            if history {
                self.history_panel(ui);
            }
        });
    }

    fn layers_panel(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.label(RichText::new(tr("Layers")).strong());
        self.cell_rows(ui);
        let n = self.editor.page.layers.len();
        let current = self.editor.page.current;
        let rows_height = (height - 150.0).max(70.0);
        egui::ScrollArea::vertical().id_salt("paint-layer-rows").max_height(rows_height).auto_shrink([false, true]).show(ui, |ui| {
            let mut rects = Vec::new();
            for at in (0..n).rev() {
                let props = self.editor.page.layers[at].props.clone();
                let (row, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click_and_drag());
                rects.push((at, row));
                let fill = if at == current {
                    ui.visuals().selection.bg_fill
                } else if r.hovered() {
                    ui.visuals().widgets.hovered.weak_bg_fill
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(row, 3.0, fill);
                // The eye.
                let eye = Rect::from_min_size(row.min + vec2(2.0, 2.0), vec2(20.0, 20.0));
                let er = ui.interact(eye, ui.scope_id().with(("layer-eye", at)), Sense::click());
                let c = ui.painter().clone();
                let tint = if props.visible { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
                c.circle_stroke(eye.center(), 6.0, Stroke::new(1.5, tint));
                if props.visible {
                    c.circle_filled(eye.center(), 2.5, tint);
                } else {
                    c.line_segment([eye.center() + vec2(-6.0, 6.0), eye.center() + vec2(6.0, -6.0)], Stroke::new(1.5, tint));
                }
                self.hits.push((Hit::LayerEye(at), eye));
                if er.clicked() {
                    self.editor.set_layer(at, Props { visible: !props.visible, ..props.clone() });
                }
                er.on_hover_text(tr("Show or hide this layer"));
                // A little picture of what is on it.
                let thumb = Rect::from_min_size(row.min + vec2(26.0, 3.0), vec2(26.0, 18.0));
                self.paint_thumbnail(ui, at, thumb);
                let mask_room = self.mask_thumbnails(ui, at, thumb);
                // The lock.
                let lock = Rect::from_min_size(row.max - vec2(22.0, 22.0), vec2(20.0, 20.0));
                let lr = ui.interact(lock, ui.scope_id().with(("layer-lock", at)), Sense::click());
                let body = Rect::from_center_size(lock.center() + vec2(0.0, 2.5), vec2(9.0, 7.0));
                let lt = if props.locked { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
                c.rect_filled(body, 1.0, if props.locked { lt } else { Color32::TRANSPARENT });
                c.rect_stroke(body, 1.0, Stroke::new(1.2, lt), StrokeKind::Inside);
                c.circle_stroke(lock.center() + vec2(if props.locked { 0.0 } else { 3.0 }, -2.0), 3.0, Stroke::new(1.2, lt));
                self.hits.push((Hit::LayerLock(at), lock));
                if lr.clicked() {
                    self.editor.set_layer(at, Props { locked: !props.locked, ..props.clone() });
                }
                lr.on_hover_text(tr("Lock this layer so nothing can be painted on it"));
                // The name, or a box to change it.
                let has_planes = self.editor.page.plane_count() > 0 && matches!(self.editor.page.layers[at].surface, Surface::Indexed(_));
                let name_rect = Rect::from_min_max(row.min + vec2(56.0 + mask_room, 0.0), row.max - vec2(if has_planes { 46.0 } else { 24.0 }, 0.0));
                if has_planes {
                    // The arrow that opens this layer's bitplane rows.
                    let arrow = Rect::from_min_size(pos2(row.max.x - 44.0, row.min.y + 2.0), vec2(20.0, 20.0));
                    let ar = ui.interact(arrow, ui.scope_id().with(("layer-planes", at)), Sense::click());
                    let open = self.planes_open == Some(at);
                    let m = arrow.center();
                    let corners = if open { [m + vec2(-4.0, -2.0), m + vec2(4.0, -2.0), m + vec2(0.0, 4.0)] } else { [m + vec2(-2.0, -4.0), m + vec2(-2.0, 4.0), m + vec2(4.0, 0.0)] };
                    c.add(egui::Shape::convex_polygon(corners.to_vec(), ui.visuals().text_color(), Stroke::NONE));
                    self.hits.push((Hit::PlanesArrow(at), arrow));
                    if ar.clicked() {
                        self.planes_open = if open { None } else { Some(at) };
                    }
                    ar.on_hover_text(tr("Show this layer's bitplanes, to edit them one at a time"));
                }
                if self.renaming.as_ref().is_some_and(|(i, _)| *i == at) {
                    let mut done = None;
                    if let Some((_, text)) = &mut self.renaming {
                        let edit = ui.put(name_rect.shrink2(vec2(0.0, 2.0)), egui::TextEdit::singleline(text));
                        if self.rename_focus {
                            edit.request_focus();
                            self.rename_focus = !edit.has_focus();
                        }
                        // Esc gives the change up; Enter, or a click elsewhere, keeps it.
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            done = Some(false);
                        } else if edit.lost_focus() {
                            done = Some(true);
                        }
                    }
                    if let Some(keep) = done {
                        if let (true, Some((i, text))) = (keep, self.renaming.take()) {
                            self.editor.set_layer(i, Props { name: text, ..props.clone() });
                        }
                        self.renaming = None;
                    }
                } else {
                    ui.painter().text(name_rect.left_center(), Align2::LEFT_CENTER, &props.name, FontId::proportional(13.0), ui.visuals().text_color());
                }
                self.hits.push((Hit::LayerRow(at), row));
                if r.clicked() {
                    self.editor.select_layer(at);
                }
                if r.double_clicked() {
                    self.renaming = Some((at, props.name.clone()));
                    self.rename_focus = true;
                }
                if r.drag_started() {
                    self.layer_drag = Some(at);
                }
                if has_planes {
                    if r.secondary_clicked() {
                        self.editor.select_layer(at);
                    }
                    crate::fit::context_menu(&r, |ui| self.plane_menu(ui));
                    if self.planes_open == Some(at) {
                        self.plane_rows(ui, at);
                    }
                }
            }
            // Dropping a dragged row where the pointer is moves the layer there.
            if let Some(from) = self.layer_drag {
                if let Some(p) = ui.input(|i| i.pointer.latest_pos())
                    && let Some((to, row)) = rects.iter().find(|(_, r)| r.y_range().contains(p.y)).copied()
                {
                    ui.painter().line_segment([row.left_top(), row.right_top()], Stroke::new(2.0, ui.visuals().selection.stroke.color));
                    if ui.input(|i| i.pointer.any_released()) {
                        self.layer_drag = None;
                        if to != from {
                            self.editor.move_layer(from, to);
                            self.editor.select_layer(to);
                        }
                    }
                } else if ui.input(|i| i.pointer.any_released()) {
                    self.layer_drag = None;
                }
            }
        });
        let at = self.editor.page.current;
        let props = self.editor.page.layers[at].props.clone();
        // Opacity and mode of the current layer.
        let mut opacity = self.opacity_edit.filter(|(i, _)| *i == at).map_or(props.opacity, |(_, v)| v);
        let slider = ui.add(egui::Slider::new(&mut opacity, 0..=100).suffix("%").text(tr("Opacity")));
        if slider.changed() {
            self.opacity_edit = Some((at, opacity));
        }
        if (slider.drag_stopped() || (slider.changed() && !slider.dragged() && !slider.has_focus()) || slider.lost_focus())
            && let Some((i, v)) = self.opacity_edit.take()
            && i < self.editor.page.layers.len()
        {
            let p = self.editor.page.layers[i].props.clone();
            self.editor.set_layer(i, Props { opacity: v, ..p });
        }
        ui.horizontal(|ui| {
            ui.label(tr("Mode"));
            let mut blend = props.blend;
            egui::ComboBox::from_id_salt("paint-layer-blend").selected_text(blend_name(blend)).show_ui(ui, |ui| {
                for b in Blend::ALL {
                    ui.selectable_value(&mut blend, b, blend_name(b));
                }
            });
            if blend != props.blend {
                self.editor.set_layer(at, Props { blend, ..props.clone() });
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut button = |ui: &mut egui::Ui, hit: Hit, label: &str, hover: &str, enabled: bool| -> bool {
                let r = ui.add_enabled(enabled, egui::Button::new(label)).on_hover_text(hover);
                self.hits.push((hit, r.rect));
                r.clicked()
            };
            let (can_delete, can_merge) = (n > 1, current > 0);
            if button(ui, Hit::LayerNew, tr("New"), tr("Add a clear layer above this one"), true) {
                self.editor.new_layer();
            }
            if button(ui, Hit::LayerCopy, tr("Copy"), tr("Make a copy of this layer"), true) {
                self.editor.duplicate_layer();
            }
            if button(ui, Hit::LayerDelete, tr("Delete"), tr("Delete this layer"), can_delete) {
                self.editor.delete_layer(current);
            }
            if button(ui, Hit::LayerMerge, tr("Merge down"), tr("Join this layer into the one below"), can_merge) {
                self.editor.merge_down(current);
            }
            if button(ui, Hit::LayerUp, tr("Up"), tr("Move this layer up"), current + 1 < n) {
                self.editor.move_layer(current, current + 1);
            }
            if button(ui, Hit::LayerDown, tr("Down"), tr("Move this layer down"), current > 0) {
                self.editor.move_layer(current, current - 1);
            }
        });
        self.mask_panel_menu(ui);
    }

    /// The rows of a layer's bitplanes: an eye each, and a click to draw on that plane.
    fn plane_rows(&mut self, ui: &mut egui::Ui, at: usize) {
        let alt = ui.input(|i| i.modifiers.alt);
        for p in 0..self.editor.page.plane_count() {
            let (row, r) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
            let chosen = self.editor.page.current == at && self.editor.page.plane == Some(p);
            let view = self.editor.page.plane_view;
            let fill = if chosen {
                ui.visuals().selection.bg_fill
            } else if r.hovered() {
                ui.visuals().widgets.hovered.weak_bg_fill
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(row, 3.0, fill);
            let shown = view.hidden >> p & 1 == 0;
            let eye = Rect::from_min_size(row.min + vec2(28.0, 0.0), vec2(20.0, 20.0));
            let er = ui.interact(eye, ui.scope_id().with(("plane-eye", at, p)), Sense::click());
            let tint = if shown { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
            let c = ui.painter().clone();
            c.circle_stroke(eye.center(), 5.0, Stroke::new(1.5, tint));
            if shown {
                c.circle_filled(eye.center(), 2.0, tint);
            } else {
                c.line_segment([eye.center() + vec2(-5.0, 5.0), eye.center() + vec2(5.0, -5.0)], Stroke::new(1.5, tint));
            }
            self.hits.push((Hit::PlaneEye(p), eye));
            if er.clicked() {
                self.editor.show_plane(p, !shown);
            }
            er.on_hover_text(tr("Show or hide this bitplane, for looking only: the picture isn't changed"));
            let label = if view.alone == Some(p) { crate::i18n::tf!("Bitplane {p} (alone)") } else { crate::i18n::tf!("Bitplane {p}") };
            ui.painter().text(row.min + vec2(52.0, 10.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), ui.visuals().text_color());
            self.hits.push((Hit::Plane(p), row));
            if r.clicked() {
                self.editor.select_layer(at);
                if alt {
                    self.editor.show_plane_alone(if view.alone == Some(p) { None } else { Some(p) });
                } else {
                    self.editor.edit_plane(p);
                }
            }
            if r.secondary_clicked() {
                self.editor.select_layer(at);
                self.editor.edit_plane(p);
            }
            crate::fit::context_menu(&r, |ui| self.plane_menu(ui));
            r.on_hover_text(tr("Click to draw on this bitplane; Alt-click to see it alone"));
        }
    }

    /// The menu of the bitplane commands, on a layer's row and on a plane's.
    fn plane_menu(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let items = [
            (PlaneAct::Edit, tr("Edit as bitplanes"), ""),
            (PlaneAct::Back, tr("Back to colours"), ""),
            (PlaneAct::ShowAlone, tr("Show this plane alone"), ""),
            (PlaneAct::ShowColours, tr("Show colours"), ""),
            (PlaneAct::Clear, tr("Clear this bitplane"), ""),
            (PlaneAct::Invert, tr("Invert this bitplane"), ""),
            (PlaneAct::CopyTo, tr("Copy this bitplane to\u{2026}"), ""),
            (PlaneAct::Swap, tr("Swap bitplanes\u{2026}"), tr("Swaps the two bitplanes in every layer, and the palette's colours with them so that the picture looks the same. If a colour is locked, only the pixels move.")),
        ];
        for (act, label, hover) in items {
            if matches!(act, PlaneAct::ShowAlone | PlaneAct::Clear) {
                ui.separator();
            }
            let mut r = ui.add_enabled(self.plane_can(act), egui::Button::new(label));
            if !hover.is_empty() {
                r = r.on_hover_text(hover);
            }
            if r.clicked() {
                chosen = Some(act);
                ui.close();
            }
        }
        if let Some(act) = chosen {
            self.plane_action(act);
        }
    }

    /// Whether a bitplane command can be done now.
    pub(super) fn plane_can(&self, act: PlaneAct) -> bool {
        let page = &self.editor.page;
        let count = page.plane_count();
        let unlocked = !page.layers[page.current].props.locked;
        match act {
            PlaneAct::Edit => count > 0,
            PlaneAct::Back => page.plane.is_some(),
            PlaneAct::ShowAlone => count > 0,
            PlaneAct::ShowColours => page.plane_view != Default::default(),
            PlaneAct::Clear | PlaneAct::Invert => count > 0 && unlocked,
            PlaneAct::CopyTo | PlaneAct::Swap => count > 1 && (unlocked || act == PlaneAct::Swap),
        }
    }

    /// Does a bitplane command, on the plane being drawn on (or plane 0).
    pub(super) fn plane_action(&mut self, act: PlaneAct) {
        if !self.plane_can(act) {
            return;
        }
        let plane = self.editor.working_plane();
        match act {
            PlaneAct::Edit => {
                self.editor.edit_plane(plane);
            }
            PlaneAct::Back => self.editor.leave_plane(),
            PlaneAct::ShowAlone => self.editor.show_plane_alone(Some(plane)),
            PlaneAct::ShowColours => self.editor.show_colours(),
            PlaneAct::Clear => {
                self.editor.clear_plane(plane);
            }
            PlaneAct::Invert => {
                self.editor.invert_plane(plane);
            }
            PlaneAct::CopyTo => self.open_box(super::paint_tools_host::BoxKind::PlanesCopy),
            PlaneAct::Swap => self.open_box(super::paint_tools_host::BoxKind::PlanesSwap),
        }
    }

    /// What replaces the palette strip on a bitplane: the two inks, 1 (set) in white and 0 (clear) in black.
    fn plane_strip(&mut self, ui: &mut egui::Ui, area: Rect) {
        let (fg, bg) = (self.editor.plane_fg, self.editor.plane_bg);
        for (k, bit) in [1u8, 0].into_iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(0.0, k as f32 * 30.0), vec2(area.width(), 28.0));
            let r = ui.interact(rect, ui.scope_id().with(("plane-ink", bit)), Sense::click());
            let (fill, ink) = if bit == 1 { (Color32::WHITE, Color32::BLACK) } else { (Color32::BLACK, Color32::WHITE) };
            ui.painter().rect_filled(rect, 0.0, fill);
            ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::GRAY), StrokeKind::Inside);
            if fg == bit {
                ui.painter().rect_stroke(rect.shrink(2.0), 0.0, Stroke::new(2.0, Color32::from_rgb(220, 60, 60)), StrokeKind::Inside);
            }
            if bg == bit {
                let m = Rect::from_min_size(rect.right_top() + vec2(-8.0, 3.0), vec2(5.0, 5.0));
                ui.painter().rect_filled(m, 0.0, Color32::from_rgb(60, 120, 220));
            }
            let label = if bit == 1 { tr("1 (set)") } else { tr("0 (clear)") };
            ui.painter().text(rect.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(11.0), ink);
            self.hits.push((Hit::PlaneInk(bit), rect));
            if r.clicked() {
                self.editor.set_plane_ink(Pen::Left, bit == 1);
            }
            if r.secondary_clicked() {
                self.editor.set_plane_ink(Pen::Right, bit == 1);
            }
            r.on_hover_text(tr("Left-click for the foreground, right-click for the background"));
        }
        let back = Rect::from_min_size(area.min + vec2(0.0, 64.0), vec2(area.width(), 36.0));
        let r = ui.put(back, egui::Button::new(RichText::new(tr("Back to colours")).size(10.0)));
        self.hits.push((Hit::PlaneBack, back));
        if r.clicked() {
            self.editor.leave_plane();
        }
        r.on_hover_text(tr("Leave the bitplane and paint with the palette again"));
    }

    fn paint_thumbnail(&self, ui: &egui::Ui, at: usize, rect: Rect) {
        let layer = &self.editor.page.layers[at];
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, Color32::from_gray(70));
        let (cols, rows) = (13usize, 9usize);
        let (cw, ch) = (rect.width() / cols as f32, rect.height() / rows as f32);
        for j in 0..rows {
            for i in 0..cols {
                let (x, y) = ((i * layer.width / cols) as i32, (j * layer.height / rows) as i32);
                let Some(ink) = layer.ink_at(x - layer.props.offset.0, y - layer.props.offset.1) else { continue };
                let c = match (&layer.surface, ink) {
                    (Surface::Indexed(_), Ink::Index(k)) => self.editor.page.ham_value_colour_if_values(k),
                    (_, Ink::Rgb(c)) => c,
                    (_, Ink::Index(k)) => self.editor.page.palette.get(k),
                };
                painter.rect_filled(Rect::from_min_size(rect.min + vec2(i as f32 * cw, j as f32 * ch), vec2(cw.ceil(), ch.ceil())), 0.0, Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(140)), StrokeKind::Outside);
    }

    fn history_panel(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tr("History")).strong());
        let (names, at) = self.editor.steps();
        let mut go = None;
        egui::ScrollArea::vertical().id_salt("paint-history").auto_shrink([false, false]).show(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                let text = if i > at { RichText::new(name).color(ui.visuals().weak_text_color()) } else { RichText::new(name) };
                let r = ui.selectable_label(i == at, text);
                self.hits.push((Hit::Step(i), r.rect));
                if r.clicked() {
                    go = Some(i);
                }
            }
        });
        if let Some(i) = go {
            self.editor.go_to_step(i);
        }
    }
}

/// Whether the page is what's on top at `p`: nothing (a box, a menu, a pop-up) drawn over it there.
fn page_on_top(ctx: &egui::Context, page: egui::LayerId, p: Pos2) -> bool {
    ctx.layer_id_at(p).is_none_or(|top| top == page)
}

fn blend_name(b: Blend) -> &'static str {
    match b {
        Blend::Normal => tr("Normal"),
        Blend::Multiply => tr("Multiply"),
        Blend::Screen => tr("Screen"),
        Blend::Overlay => tr("Overlay"),
        Blend::Darken => tr("Darken"),
        Blend::Lighten => tr("Lighten"),
        Blend::Add => tr("Add"),
        Blend::Difference => tr("Difference"),
    }
}

//! A picture: its size, the pixel's shape, its palette and a stack of layers, with the painting that goes through
//! each layer's locks and the format's limits, and undo that keeps only the rectangles that changed.
//!
//! A picture is flattened (see `flatten`) to what is seen. Painting happens on the current layer. A stroke is
//! begun, painted and ended; ending it applies the format's cell rules to what is seen and records the change.
//! Everything that changes the picture (strokes, layer operations, palette edits) is one undoable step.

use super::cell_attrs::{self, CellAttr};
use super::cellpaint;
use super::flatten::{self, Flat, Slot};
use super::format::{self, Format};
use super::palette::{Matcher, Palette, Rgb};
use super::raster::{self, Pt, Shape, Style};

mod cell_ops;
mod charset;
mod cells;
mod ham;
mod mask;
mod tiles;
mod to_layer;
mod whole;
pub use cell_ops::{CellBlock, CellClip};
pub(in crate::paint) use ham::wide;
pub use ham::{HamState, ModeSnap};
pub use mask::{GreyMask, MaskStart, MaskView};
pub use tiles::{hardware_note, pens_of, own_colour_slots, shared_colour_slots, MOST_PIXELS as MOST_TILE_PIXELS, MapTool, TileMap, TileTurn, tile_format};
pub use to_layer::NUDGE_LAYER;
pub use whole::WholeSnap;

/// A pixel's colour, as the page is painted with it: a palette index, or a colour of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Index(u8),
    Rgb(Rgb),
}

/// How a layer combines with what lies under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Add,
    Difference,
}

impl Blend {
    pub const ALL: [Blend; 8] = [Blend::Normal, Blend::Multiply, Blend::Screen, Blend::Overlay, Blend::Darken, Blend::Lighten, Blend::Add, Blend::Difference];

    pub fn name(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiply",
            Blend::Screen => "Screen",
            Blend::Overlay => "Overlay",
            Blend::Darken => "Darken",
            Blend::Lighten => "Lighten",
            Blend::Add => "Add",
            Blend::Difference => "Difference",
        }
    }
}

/// A rectangle of pixels, from its first corner up to but not including its last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    pub fn empty() -> Rect {
        Rect { x0: 0, y0: 0, x1: 0, y1: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    pub fn width(&self) -> i32 {
        (self.x1 - self.x0).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.y1 - self.y0).max(0)
    }

    pub fn union(self, o: Rect) -> Rect {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        Rect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }

    pub fn intersect(self, o: Rect) -> Rect {
        let r = Rect { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) };
        if r.is_empty() { Rect::empty() } else { r }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    fn with_point(self, x: i32, y: i32) -> Rect {
        self.union(Rect::new(x, y, x + 1, y + 1))
    }

    fn shifted(self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x0 + dx, self.y0 + dy, self.x1 + dx, self.y1 + dy)
    }
}

/// A layer's pixels: palette indexes, or colours (for HAM and true colour).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Surface {
    Indexed(Vec<u8>),
    Rgb(Vec<Rgb>),
}

fn crop_vec<T: Copy>(src: &[T], src_rect: Rect, r: Rect) -> Vec<T> {
    let sw = src_rect.width() as usize;
    let mut out = Vec::with_capacity((r.width() * r.height()) as usize);
    for y in r.y0..r.y1 {
        let start = (y - src_rect.y0) as usize * sw + (r.x0 - src_rect.x0) as usize;
        out.extend_from_slice(&src[start..start + r.width() as usize]);
    }
    out
}

fn put_vec<T: Copy>(dst: &mut [T], dst_width: usize, r: Rect, src: &[T]) {
    let w = r.width() as usize;
    for (k, y) in (r.y0..r.y1).enumerate() {
        let at = y as usize * dst_width + r.x0 as usize;
        dst[at..at + w].copy_from_slice(&src[k * w..(k + 1) * w]);
    }
}

/// A rectangle of a layer, kept for undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub rect: Rect,
    pub surface: Surface,
    pub mask: Vec<u8>,
}

impl Block {
    fn crop(&self, r: Rect) -> Block {
        let surface = match &self.surface {
            Surface::Indexed(v) => Surface::Indexed(crop_vec(v, self.rect, r)),
            Surface::Rgb(v) => Surface::Rgb(crop_vec(v, self.rect, r)),
        };
        Block { rect: r, surface, mask: crop_vec(&self.mask, self.rect, r) }
    }

    fn bytes(&self) -> usize {
        self.mask.len()
            + match &self.surface {
                Surface::Indexed(v) => v.len(),
                Surface::Rgb(v) => v.len() * 3,
            }
    }
}

/// How the bitplanes of an indexed picture are shown. This is for looking only: it is never saved, never undone,
/// and never changes a pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaneView {
    /// The planes shown as if their bit were 0 (bit n of this is plane n).
    pub hidden: u8,
    /// Show only this plane, as white (set) and black (clear).
    pub alone: Option<u8>,
}

/// What a layer is, apart from its pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Props {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// Paint only where the layer already has pixels.
    pub lock_transparency: bool,
    /// 0 to 100.
    pub opacity: u8,
    pub blend: Blend,
    /// Where the layer's top left corner sits on the page.
    pub offset: (i32, i32),
}

impl Props {
    pub fn named(name: &str) -> Props {
        Props { name: name.to_string(), visible: true, locked: false, lock_transparency: false, opacity: 100, blend: Blend::Normal, offset: (0, 0) }
    }
}

/// One layer. Its size is the page's; which of its pixels have anything on them is its mask (0 nothing, 255 solid),
/// so every colour of the palette stays paintable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub width: usize,
    pub height: usize,
    pub surface: Surface,
    pub mask: Vec<u8>,
    pub props: Props,
    /// The layer mask, if it has one: how much of each pixel is let through (see `page::mask`).
    pub grey: Option<GreyMask>,
}

impl Layer {
    /// A layer with nothing on it.
    pub fn transparent(width: usize, height: usize, indexed: bool, name: &str) -> Layer {
        let n = width * height;
        let surface = if indexed { Surface::Indexed(vec![0; n]) } else { Surface::Rgb(vec![[0, 0, 0]; n]) };
        Layer { width, height, surface, mask: vec![0; n], props: Props::named(name), grey: None }
    }

    /// The layer's own place for a page pixel, if it has one.
    fn local(&self, x: i32, y: i32) -> Option<usize> {
        let (lx, ly) = (x - self.props.offset.0, y - self.props.offset.1);
        if lx < 0 || ly < 0 || lx >= self.width as i32 || ly >= self.height as i32 {
            None
        } else {
            Some(ly as usize * self.width + lx as usize)
        }
    }

    /// How much is on the layer at a page pixel, 0 to 255.
    pub fn alpha_at(&self, x: i32, y: i32) -> u8 {
        self.local(x, y).map_or(0, |i| self.mask[i])
    }

    /// What is on the layer at a page pixel, if anything.
    pub fn ink_at(&self, x: i32, y: i32) -> Option<Ink> {
        let i = self.local(x, y)?;
        if self.mask[i] == 0 {
            return None;
        }
        Some(match &self.surface {
            Surface::Indexed(v) => Ink::Index(v[i]),
            Surface::Rgb(v) => Ink::Rgb(v[i]),
        })
    }

    fn put(&mut self, i: usize, ink: Ink) {
        match (&mut self.surface, ink) {
            (Surface::Indexed(v), Ink::Index(c)) => v[i] = c,
            (Surface::Rgb(v), Ink::Rgb(c)) => v[i] = c,
            _ => return,
        }
        self.mask[i] = 255;
    }

    /// Sets or clears one bit of a pixel's palette index, leaving the other bits alone.
    fn put_bit(&mut self, i: usize, plane: u8, set: bool) {
        if let Surface::Indexed(v) = &mut self.surface {
            let bit = 1u8.checked_shl(u32::from(plane)).unwrap_or(0);
            v[i] = if set { v[i] | bit } else { v[i] & !bit };
            self.mask[i] = 255;
        }
    }

    fn full(&self) -> Rect {
        Rect::new(0, 0, self.width as i32, self.height as i32)
    }

    fn copy_block(&self, rect: Rect) -> Block {
        let r = rect.intersect(self.full());
        let surface = match &self.surface {
            Surface::Indexed(v) => Surface::Indexed(crop_vec(v, self.full(), r)),
            Surface::Rgb(v) => Surface::Rgb(crop_vec(v, self.full(), r)),
        };
        Block { rect: r, surface, mask: crop_vec(&self.mask, self.full(), r) }
    }

    fn put_block(&mut self, b: &Block) {
        if b.rect.is_empty() {
            return;
        }
        match (&mut self.surface, &b.surface) {
            (Surface::Indexed(d), Surface::Indexed(s)) => put_vec(d, self.width, b.rect, s),
            (Surface::Rgb(d), Surface::Rgb(s)) => put_vec(d, self.width, b.rect, s),
            _ => {}
        }
        put_vec(&mut self.mask, self.width, b.rect, &b.mask);
    }

    fn bytes(&self) -> usize {
        self.mask.len()
            + self.grey.as_ref().map_or(0, |g| g.grey.len())
            + match &self.surface {
                Surface::Indexed(v) => v.len(),
                Surface::Rgb(v) => v.len() * 3,
            }
    }
}

/// One thing that changed, with what it was and what it became.
#[derive(Clone, Debug)]
enum Edit {
    Pixels { layer: usize, before: Block, after: Block },
    Props { layer: usize, before: Props, after: Props },
    /// A layer put in at this place (undone by taking it out).
    Insert { at: usize, layer: Box<Layer> },
    /// A layer taken out of this place.
    Remove { at: usize, layer: Box<Layer> },
    Move { from: usize, to: usize },
    Palette { before: Box<Palette>, after: Box<Palette> },
    Flash { before: Vec<bool>, after: Vec<bool> },
    /// The cells' attributes (which colour is each cell's INK and which its PAPER).
    Attrs { before: Vec<Option<CellAttr>>, after: Vec<Option<CellAttr>> },
    /// Rows of a HAM picture's values, from this row on, whole rows each.
    HamRows { y0: usize, before: Vec<u16>, after: Vec<u16> },
    /// A change between a HAM picture's colours and its values.
    HamMode { before: Box<ModeSnap>, after: Box<ModeSnap> },
    /// A change of the picture's size: everything before and after.
    Whole { before: Box<WholeSnap>, after: Box<WholeSnap> },
    /// A layer's mask added, painted, turned off or on, or taken away.
    Grey { layer: usize, before: Option<Box<GreyMask>>, after: Option<Box<GreyMask>> },
    /// A tile map's characters, tiles and map (see `page::tiles`); the layers are drawn again from it.
    Tiles { before: Box<crate::tile_map::Project>, after: Box<crate::tile_map::Project> },
}

impl Edit {
    fn bytes(&self) -> usize {
        match self {
            Edit::Pixels { before, after, .. } => before.bytes() + after.bytes() + 64,
            Edit::Insert { layer, .. } | Edit::Remove { layer, .. } => layer.bytes() + 128,
            Edit::Flash { before, after } => before.len() + after.len() + 32,
            Edit::Attrs { before, after } => (before.len() + after.len()) * 4 + 32,
            Edit::HamRows { before, after, .. } => (before.len() + after.len()) * 2 + 32,
            Edit::HamMode { before, after } => before.bytes() + after.bytes(),
            Edit::Whole { before, after } => before.bytes() + after.bytes(),
            Edit::Grey { before, after, .. } => before.as_ref().map_or(0, |g| g.grey.len()) + after.as_ref().map_or(0, |g| g.grey.len()) + 64,
            Edit::Tiles { before, after } => Edit::tile_bytes(before, after),
            _ => 512,
        }
    }
}

#[derive(Clone, Debug)]
struct Step {
    name: String,
    edits: Vec<Edit>,
    /// The current layer before and after.
    current: (usize, usize),
}

/// The steps that can be undone, and those undone that can be done again, bounded by memory.
#[derive(Clone, Debug)]
struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    budget: usize,
}

impl History {
    fn bytes(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(|s| s.edits.iter().map(Edit::bytes).sum::<usize>()).sum()
    }

    fn push(&mut self, step: Step) {
        self.redo.clear();
        self.undo.push(step);
        while self.undo.len() > 1 && self.bytes() > self.budget {
            self.undo.remove(0);
        }
    }
}

/// Which pixels a fill takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillBy {
    /// Those of the same colour (or the same nothing) on the current layer.
    Layer,
    /// Those that look the same, from all the layers.
    Seen,
    /// All joined to the start, up to pixels seen as this colour.
    Border(u8),
}

#[derive(Clone, Debug)]
struct Stroke {
    name: String,
    layer: usize,
    before: Block,
    /// What was seen before, for the format's cell rules.
    before_seen: Option<Vec<u8>>,
    /// What has changed, in the layer's own places.
    dirty: Rect,
    /// A HAM picture's values as the stroke found them, and where it has painted since they were worked out.
    ham: Option<ham::HamStroke>,
    /// When the layer's mask is being painted rather than its pixels: the mask as the stroke found it.
    grey: Option<Vec<u8>>,
    /// The cells' attributes as the stroke found them (empty for a picture without cells).
    attrs: Vec<Option<CellAttr>>,
    /// The cells' FLASH as the stroke found them.
    flash: Vec<bool>,
}

#[derive(Clone, Debug)]
pub struct Page {
    pub format: Format,
    pub palette: Palette,
    pub width: usize,
    pub height: usize,
    /// A pixel's width for its height.
    pub aspect: f32,
    pub layers: Vec<Layer>,
    pub current: usize,
    /// The background colour of C64 multicolour cells, which every cell has.
    pub background: u8,
    /// FLASH for each cell of a format with cells, row by row.
    pub flash: Vec<bool>,
    /// Each cell's attributes (which colour is its INK and which its PAPER), row by row: set from the file a picture
    /// came from and kept up to date as cells are painted; None for a cell never set, whose are worked out from its
    /// pixels (see `cell_attrs`).
    pub cell_attrs: Vec<Option<CellAttr>>,
    /// The cells' colours hidden (the Layers panel's Cell colours row), so that the raw bitmap shows: set bits black
    /// and clear bits white. Painting then sets and clears bits. For looking only; not saved, not part of undo.
    pub colours_hidden: bool,
    /// The attribute lock: drawing changes only pixels, each cell keeping the colours it has (a pixel drawn with the
    /// left button takes its cell's INK, the right its PAPER), as the Spectrum screen designer's "Drawing colours the
    /// cells" turned off did. A setting of Paint's, not saved with the picture and not part of undo.
    pub keep_cell_colours: bool,
    /// The bitplane being drawn on, when the current layer is edited one plane at a time. Painting then sets or clears
    /// that bit of the pixels and leaves the other bits as they are. Not saved, and not part of undo.
    pub plane: Option<u8>,
    /// A CGA composite picture's artifact colour (0 to 15): painting in the second colour writes this colour's four
    /// pixels. 15 is plain white.
    pub artifact: u8,
    /// Which bitplanes are shown (for looking only).
    pub plane_view: PlaneView,
    /// Show each cell as its two colours only (for looking only; not saved, not part of undo).
    pub attrs_only: bool,
    /// A HAM6 or HAM8 picture's kept values (the layers are its colours as painted).
    pub ham: Option<HamState>,
    /// Whether the current layer's mask is painted, and shown over the picture (for looking only; not saved).
    pub masking: MaskView,
    /// The tile map the picture shows, when it is one (see `page::tiles`): the layers are its map layers.
    pub tiles: Option<Box<TileMap>>,
    /// The character set the picture shows, when it is one (see `font_sheet`): the first layer is its sheet.
    pub charset: Option<Box<crate::font_sheet::SheetInfo>>,
    history: History,
    stroke: Option<Stroke>,
}

/// How much memory undo may use by default.
pub const UNDO_BUDGET: usize = 128 << 20;

impl Page {
    /// A new picture of this format, with one layer solid in colour 0 (as a paint program's page starts).
    pub fn new(format: Format) -> Page {
        let palette = format.new_palette();
        let (width, height) = (format.width, format.height);
        let indexed = format.kind.uses_palette();
        let mut base = Layer::transparent(width, height, indexed, "Background");
        // An icon starts clear, so that it can have a see-through background; other pictures start solid, as a paint
        // program's page does.
        if !format.starts_clear {
            base.mask.fill(255);
        }
        let ham = match format.kind {
            format::Kind::Ham6 => Some(HamState::new(width * height, 4)),
            format::Kind::Ham8 => Some(HamState::new(width * height, 6)),
            format::Kind::Ham10 => Some(HamState::new(width * height, 8)),
            _ => None,
        };
        if ham.is_some()
            && let Surface::Rgb(v) = &mut base.surface
        {
            // All values 0 show the first base colour.
            v.fill(palette.get(0));
        }
        let cells = format.cells.map_or(0, |rule| format::cell_count(&rule, width, height));
        let flash = vec![false; cells];
        Page {
            aspect: format.aspect,
            format,
            palette,
            width,
            height,
            layers: vec![base],
            current: 0,
            background: 0,
            flash,
            cell_attrs: vec![None; cells],
            colours_hidden: false,
            keep_cell_colours: false,
            plane: None,
            artifact: 15,
            plane_view: PlaneView::default(),
            attrs_only: false,
            ham,
            masking: MaskView::default(),
            tiles: None,
            charset: None,
            history: History { undo: Vec::new(), redo: Vec::new(), budget: UNDO_BUDGET },
            stroke: None,
        }
    }

    /// Whether the layers hold palette indexes (or, in a HAM picture's values view, values).
    pub fn is_indexed(&self) -> bool {
        self.format.kind.uses_palette() || self.ham_values_mode()
    }

    /// How many bitplanes the picture's pixels have: the bits of a palette index. Nought when the picture isn't
    /// indexed, or is one of the cell machines (which have no planes).
    pub fn plane_count(&self) -> u8 {
        if !self.is_indexed() || self.format.cells.is_some() {
            return 0;
        }
        if self.format.kind == format::Kind::HalfBright {
            return 6;
        }
        if let Some(bits) = self.ham_bits() {
            return bits as u8 + 2;
        }
        let n = self.palette.len().max(1);
        ((usize::BITS - (n - 1).leading_zeros()) as u8).clamp(1, 8)
    }

    /// The bit of plane `plane` in an index, as an index of its own (0 or 1).
    fn plane_bit(plane: u8, index: u8) -> u8 {
        (index >> plane) & 1
    }

    pub fn rect(&self) -> Rect {
        Rect::new(0, 0, self.width as i32, self.height as i32)
    }

    pub fn set_undo_budget(&mut self, bytes: usize) {
        self.history.budget = bytes;
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// The names of the steps that can be undone, oldest first.
    pub fn undo_names(&self) -> Vec<&str> {
        self.history.undo.iter().map(|s| s.name.as_str()).collect()
    }

    /// The names of the steps that were undone, in the order they would be done again.
    pub fn redo_names(&self) -> Vec<&str> {
        self.history.redo.iter().rev().map(|s| s.name.as_str()).collect()
    }

    /// The ink as this page's layers keep it: an index on an indexed page (the nearest, for a colour), a colour on
    /// the others. None when the index isn't in the palette.
    pub fn resolve(&self, ink: Ink) -> Option<Ink> {
        if self.stroke.as_ref().is_some_and(|s| s.grey.is_some()) {
            return Some(self.mask_ink(ink));
        }
        // On a bitplane the only inks are 1 (set) and 0 (clear); a colour counts as set when it is light.
        if self.plane.is_some() && self.is_indexed() {
            return Some(Ink::Index(match ink {
                Ink::Index(i) => i & 1,
                Ink::Rgb(c) => u8::from(u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2]) >= 1275),
            }));
        }
        if let Some(count) = self.ham_value_count().filter(|_| self.ham_values_mode()) {
            // The values view: any value, and a colour is the nearest base colour.
            return match ink {
                Ink::Index(i) => (usize::from(i) < count).then_some(ink),
                Ink::Rgb(c) => Some(Ink::Index(self.palette.nearest(c))),
            };
        }
        match (self.is_indexed(), ink) {
            (true, Ink::Index(i)) => (usize::from(i) < self.palette.len()).then_some(ink),
            (true, Ink::Rgb(c)) => Some(Ink::Index(self.palette.nearest(c))),
            (false, Ink::Rgb(_)) => Some(ink),
            (false, Ink::Index(i)) => (usize::from(i) < self.palette.len()).then(|| Ink::Rgb(self.palette.get(i))),
        }
    }

    // Painting.

    /// Starts a stroke on the current layer. Nothing can be painted until it is.
    pub fn begin_stroke(&mut self, name: &str) {
        if self.stroke.is_some() {
            self.end_stroke();
        }
        let layer = self.current;
        let before = self.layers[layer].copy_block(self.layers[layer].full());
        let before_seen = self.format.cells.map(|_| flatten::flatten(self).index);
        let ham = self.ham_begin();
        let grey = self.mask_stroke_start(layer);
        let attrs = self.cell_attrs.clone();
        if let Some(seen) = &before_seen
            && grey.is_none()
            && self.bits_painting()
        {
            // Painting bits needs every cell's INK and PAPER to hand.
            self.set_all_attrs(seen);
        }
        let flash = self.flash.clone();
        self.stroke = Some(Stroke { name: name.to_string(), layer, before, before_seen, dirty: Rect::empty(), ham, grey, attrs, flash });
    }

    /// Paints one pixel of the current layer, if the layer, the picture and the format let it. Returns whether it did.
    pub fn plot(&mut self, x: i32, y: i32, ink: Ink) -> bool {
        if self.bits_painting() {
            let ink = self.bit_ink(x, y, ink);
            return self.plot_resolved(x, y, ink);
        }
        match self.resolve(ink) {
            Some(ink) => self.plot_resolved(x, y, ink),
            None => false,
        }
    }

    fn plot_resolved(&mut self, x: i32, y: i32, ink: Ink) -> bool {
        let plane = self.plane;
        let Some(stroke) = &self.stroke else { return false };
        let layer = &mut self.layers[stroke.layer];
        if layer.props.locked {
            return false;
        }
        let Some(i) = layer.local(x, y) else { return false };
        if stroke.grey.is_some() {
            return self.plot_mask(i, x, y, ink);
        }
        if layer.props.lock_transparency && layer.mask[i] == 0 {
            return false;
        }
        match (plane, ink) {
            (Some(p), Ink::Index(b)) => layer.put_bit(i, p, b & 1 == 1),
            _ => layer.put(i, ink),
        }
        let (lx, ly) = (x - layer.props.offset.0, y - layer.props.offset.1);
        if let Some(s) = &mut self.stroke {
            s.dirty = s.dirty.with_point(lx, ly);
        }
        Self::ham_mark(&mut self.stroke, x, y);
        true
    }

    /// Paints every point. Returns how many it painted.
    pub fn plot_all(&mut self, points: &[Pt], ink: Ink) -> usize {
        if self.bits_painting() {
            return points.iter().filter(|&&(x, y)| self.plot(x, y, ink)).count();
        }
        let Some(ink) = self.resolve(ink) else { return 0 };
        if let Some(n) = self.plot_fast(points, ink) {
            return n;
        }
        points.iter().filter(|&&(x, y)| self.plot_resolved(x, y, ink)).count()
    }

    /// `plot_resolved` for a whole list on a layer of the ink's own kind, with no bitplane and no HAM to keep: the
    /// layer is looked up once and the changed box worked out once. None when it doesn't apply.
    fn plot_fast(&mut self, points: &[Pt], ink: Ink) -> Option<usize> {
        let stroke = self.stroke.as_mut().filter(|s| s.ham.is_none() && s.grey.is_none())?;
        let layer = &mut self.layers[stroke.layer];
        if layer.props.locked || self.plane.is_some() {
            return None;
        }
        let (ox, oy) = layer.props.offset;
        let (w, h) = (layer.width as i32, layer.height as i32);
        let keep = layer.props.lock_transparency;
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let mut n = 0;
        let Layer { surface, mask, .. } = layer;
        macro_rules! run {
            ($v:expr, $c:expr) => {
                for &(x, y) in points {
                    let (lx, ly) = (x - ox, y - oy);
                    if lx < 0 || ly < 0 || lx >= w || ly >= h {
                        continue;
                    }
                    let i = ly as usize * w as usize + lx as usize;
                    if keep && mask[i] == 0 {
                        continue;
                    }
                    $v[i] = $c;
                    mask[i] = 255;
                    n += 1;
                    x0 = x0.min(lx);
                    x1 = x1.max(lx);
                    y0 = y0.min(ly);
                    y1 = y1.max(ly);
                }
            };
        }
        match (surface, ink) {
            (Surface::Indexed(v), Ink::Index(c)) => run!(v, c),
            (Surface::Rgb(v), Ink::Rgb(c)) => run!(v, c),
            _ => return None,
        }
        if n > 0 {
            stroke.dirty = stroke.dirty.union(Rect::new(x0, y0, x1 + 1, y1 + 1));
        }
        Some(n)
    }

    /// Paints a shape: the fill in `fg` and, for `Both`, the outline over it in `bg`.
    pub fn plot_shape(&mut self, shape: &Shape, style: Style, fg: Ink, bg: Ink) {
        for (k, part) in shape.layers(style).into_iter().enumerate() {
            self.plot_all(part, if k == 0 { fg } else { bg });
        }
    }

    /// Sets the colours of the cell at (`cx`, `cy`) in the open stroke: its INK and PAPER to these colours (None leaves
    /// one as it is) with the same pixels set. Returns whether any pixel changed.
    pub fn paint_cell(&mut self, cx: i32, cy: i32, ink: Option<u8>, paper: Option<u8>) -> bool {
        self.paint_cell_slot(cx, cy, ink, paper, None)
    }

    /// As [`Page::paint_cell`], with the one of a multicolour cell's three colours to change (1 to 3, the bit pairs 01,
    /// 10 and 11).
    pub fn paint_cell_slot(&mut self, cx: i32, cy: i32, ink: Option<u8>, paper: Option<u8>, slot: Option<usize>) -> bool {
        let Some(rule) = self.format.cells else { return false };
        if self.stroke.is_none() || cx < 0 || cy < 0 {
            return false;
        }
        let (x0, y0) = (cx * rule.width as i32, cy * rule.height as i32);
        let cell_rect = Rect::new(x0, y0, (x0 + rule.width as i32).min(self.width as i32), (y0 + rule.height as i32).min(self.height as i32)).intersect(self.rect());
        if cell_rect.is_empty() {
            return false;
        }
        let mut flat = flatten::Flat::new(self);
        flatten::flatten_rect(self, &mut flat, cell_rect);
        let places: Vec<(i32, i32)> = (cell_rect.y0..cell_rect.y1).flat_map(|y| (cell_rect.x0..cell_rect.x1).map(move |x| (x, y))).collect();
        let cell: Vec<u8> = places.iter().map(|&(x, y)| flat.index[y as usize * self.width + x as usize]).collect();
        let at = self.cell_number(cx, cy);
        let was = cell_attrs::now(&rule, self.background, self.format.id, at.and_then(|i| self.cell_attrs.get(i).copied().flatten()), &cell);
        let (new, attr) = cellpaint::recolour_slot(&rule, self.background, &cell, was, ink, paper, slot);
        // The colours are the cell's own even where no pixel shows them (a hidden INK).
        let mut any = false;
        if let Some(slot) = at.and_then(|i| self.cell_attrs.get_mut(i))
            && *slot != Some(attr)
        {
            *slot = Some(attr);
            any = true;
        }
        for (k, &(x, y)) in places.iter().enumerate() {
            if new[k] != cell[k] {
                any |= self.plot_resolved(x, y, Ink::Index(new[k]));
            }
        }
        any
    }

    /// The cells (as page rectangles) the open stroke would have to change to keep the format's rules: where it is
    /// about to recolour or refuse. Empty when there is no stroke or no cells.
    pub fn stroke_clashes(&self) -> Vec<Rect> {
        let (Some(rule), Some(stroke)) = (self.format.cells, &self.stroke) else { return Vec::new() };
        let Some(before) = &stroke.before_seen else { return Vec::new() };
        let mut after = flatten::flatten(self).index;
        let layer = &self.layers[stroke.layer];
        let dirty = stroke.dirty.shifted(layer.props.offset.0, layer.props.offset.1);
        let changes = format::enforce(&rule, self.format.clash, &self.palette, self.background, (self.width, self.height), before, &mut after, dirty);
        let mut cells: Vec<(i32, i32)> = changes.iter().map(|&(x, y, _)| (x / rule.width as i32, y / rule.height as i32)).collect();
        cells.sort_unstable();
        cells.dedup();
        cells
            .into_iter()
            .map(|(cx, cy)| Rect::new(cx * rule.width as i32, cy * rule.height as i32, ((cx + 1) * rule.width as i32).min(self.width as i32), ((cy + 1) * rule.height as i32).min(self.height as i32)))
            .collect()
    }

    /// Sets how much of a pixel already painted on the current layer shows, 0 to 255 (a part-transparent pixel moved
    /// from elsewhere keeps its coverage this way). Does nothing on a clear pixel, on a locked layer or while a mask
    /// is being painted.
    pub fn set_coverage(&mut self, x: i32, y: i32, coverage: u8) -> bool {
        let Some(stroke) = self.stroke.as_ref().filter(|s| s.grey.is_none()) else { return false };
        let layer = &mut self.layers[stroke.layer];
        if layer.props.locked {
            return false;
        }
        match layer.local(x, y) {
            Some(i) if layer.mask[i] != 0 && coverage != 0 => layer.mask[i] = coverage,
            _ => return false,
        }
        true
    }

    /// Takes the paint off a pixel of the current layer (leaving it clear), if the layer lets it.
    pub fn erase(&mut self, x: i32, y: i32) -> bool {
        if self.stroke.as_ref().is_some_and(|s| s.grey.is_some()) {
            // On the mask, taking paint off hides the pixel.
            return self.plot(x, y, Ink::Rgb([0, 0, 0]));
        }
        let Some(stroke) = &self.stroke else { return false };
        let layer = &mut self.layers[stroke.layer];
        if layer.props.locked || layer.props.lock_transparency {
            return false;
        }
        let Some(i) = layer.local(x, y) else { return false };
        layer.mask[i] = 0;
        let (lx, ly) = (x - layer.props.offset.0, y - layer.props.offset.1);
        if let Some(s) = &mut self.stroke {
            s.dirty = s.dirty.with_point(lx, ly);
        }
        Self::ham_mark(&mut self.stroke, x, y);
        true
    }

    /// Ends the stroke: the format's cell rules are applied to what is seen, and what changed becomes one undo step.
    /// Gives the rectangle (of the page) to draw again, or none if nothing changed.
    pub fn end_stroke(&mut self) -> Option<Rect> {
        self.ham_live();
        let mut stroke = self.stroke.take()?;
        if let Some(before) = stroke.grey.take() {
            return self.end_mask_stroke(stroke, before);
        }
        if self.tiles.is_some() {
            return self.end_tile_stroke(stroke);
        }
        if let (Some(rule), Some(before)) = (self.format.cells, stroke.before_seen.take()) {
            let mut after = flatten::flatten(self).index;
            let page_dirty = stroke.dirty.shifted(self.layers[stroke.layer].props.offset.0, self.layers[stroke.layer].props.offset.1);
            let changes = format::enforce(&rule, self.format.clash, &self.palette, self.background, (self.width, self.height), &before, &mut after, page_dirty);
            let layer = &mut self.layers[stroke.layer];
            for (x, y, c) in changes {
                if let Some(i) = layer.local(x, y) {
                    layer.put(i, Ink::Index(c));
                    let (lx, ly) = (x - layer.props.offset.0, y - layer.props.offset.1);
                    stroke.dirty = stroke.dirty.with_point(lx, ly);
                }
            }
            let page_dirty = stroke.dirty.shifted(self.layers[stroke.layer].props.offset.0, self.layers[stroke.layer].props.offset.1);
            self.attrs_after_stroke(&before, &after, page_dirty);
        }
        let attrs = (self.cell_attrs != stroke.attrs).then(|| Edit::Attrs { before: std::mem::take(&mut stroke.attrs), after: self.cell_attrs.clone() });
        let flash = (self.flash != stroke.flash).then(|| Edit::Flash { before: std::mem::take(&mut stroke.flash), after: self.flash.clone() });
        if self.format.composite && self.artifact != 15 && !stroke.dirty.is_empty() {
            // The artifact ink: what the stroke set in a one-bit picture becomes the four pixels of its colour.
            let pattern = super::composite::pattern_of(self.artifact);
            let layer = &mut self.layers[stroke.layer];
            let (width, offset, d) = (layer.width, layer.props.offset, stroke.dirty.intersect(layer.full()));
            if let (Surface::Indexed(now), Surface::Indexed(old)) = (&mut layer.surface, &stroke.before.surface) {
                for y in d.y0..d.y1 {
                    for x in d.x0..d.x1 {
                        let i = y as usize * width + x as usize;
                        if now[i] == 1 && old.get(i) != Some(&1) {
                            now[i] = pattern[(x + offset.0).rem_euclid(4) as usize];
                        }
                    }
                }
            }
        }
        if stroke.dirty.is_empty() {
            if let Some(hs) = stroke.ham.take() {
                self.ham_restore(hs);
            }
            // Only the cells' attributes or FLASH changed (a hidden INK painted): a step of its own.
            let edits: Vec<Edit> = attrs.into_iter().chain(flash).collect();
            if edits.is_empty() {
                return None;
            }
            self.history.push(Step { name: stroke.name, edits, current: (stroke.layer, stroke.layer) });
            return Some(self.rect());
        }
        let layer = &self.layers[stroke.layer];
        let mut edits = vec![Edit::Pixels { layer: stroke.layer, before: stroke.before.crop(stroke.dirty), after: layer.copy_block(stroke.dirty) }];
        edits.extend(attrs);
        edits.extend(flash);
        let offset = layer.props.offset;
        let mut shown = stroke.dirty.shifted(offset.0, offset.1).intersect(self.rect());
        if let Some(hs) = stroke.ham.take() {
            // The values to the right of the change look different too.
            if let Some(e) = self.ham_finish(hs) {
                edits.push(e);
            }
            shown.x1 = self.width as i32;
        }
        self.ham_forget_error();
        self.history.push(Step { name: stroke.name, edits, current: (stroke.layer, stroke.layer) });
        Some(shown)
    }

    /// Forgets the open stroke without putting the layer back (but a HAM picture's values go back).
    fn drop_stroke(&mut self) {
        if let Some(hs) = self.stroke.take().and_then(|s| s.ham) {
            self.ham_restore(hs);
        }
        self.tile_stroke_gone();
    }

    /// Gives the stroke up, putting the layer back as it was.
    pub fn cancel_stroke(&mut self) {
        if let Some(s) = self.stroke.take() {
            self.tile_stroke_gone();
            self.layers[s.layer].put_block(&s.before);
            if self.format.cells.is_some() {
                self.cell_attrs = s.attrs;
                self.flash = s.flash;
            }
            if let (Some(before), Some(g)) = (s.grey, &mut self.layers[s.layer].grey) {
                g.grey = before;
            }
            if let Some(hs) = s.ham {
                self.ham_restore(hs);
            }
        }
    }

    /// A whole stroke: begun, painted by `f`, ended.
    pub fn stroke<R>(&mut self, name: &str, f: impl FnOnce(&mut Page) -> R) -> (R, Option<Rect>) {
        self.begin_stroke(name);
        let r = f(self);
        (r, self.end_stroke())
    }

    /// The pixels a fill from here would take.
    pub fn fill_region(&self, x: i32, y: i32, by: FillBy) -> Vec<Pt> {
        let (w, h) = (self.width as i32, self.height as i32);
        match by {
            FillBy::Layer if self.mask_edited().is_some() => self.mask_fill_region(x, y),
            FillBy::Layer => {
                let layer = &self.layers[self.current];
                let plane = self.plane.filter(|_| self.is_indexed());
                // On a bitplane, pixels are the same when that plane's bit is.
                let at = |x: i32, y: i32| {
                    let ink = (layer.alpha_at(x, y) > 0).then(|| layer.ink_at(x, y)).flatten();
                    match (plane, ink) {
                        (Some(p), Some(Ink::Index(v))) => Some(Ink::Index(Self::plane_bit(p, v))),
                        _ => ink,
                    }
                };
                let start = at(x, y);
                raster::flood(w, h, (x, y), |px, py| at(px, py) == start)
            }
            FillBy::Seen => {
                let flat = flatten::flatten(self);
                let plane = self.plane.filter(|_| self.is_indexed());
                let key = |px: i32, py: i32| {
                    let i = py as usize * self.width + px as usize;
                    let index = if flat.index.is_empty() { None } else { Some(plane.map_or(flat.index[i], |p| Self::plane_bit(p, flat.index[i]))) };
                    // The colour only tells pixels apart when the whole index counts.
                    (flat.alpha[i], index, if plane.is_some() { [0, 0, 0] } else { flat.rgb[i] })
                };
                let start = if x >= 0 && y >= 0 && x < w && y < h { key(x, y) } else { return Vec::new() };
                raster::flood(w, h, (x, y), |px, py| key(px, py) == start)
            }
            FillBy::Border(edge) => {
                let flat = flatten::flatten(self);
                let edge_rgb = self.palette.get(edge);
                let plane = self.plane.filter(|_| self.is_indexed());
                let is_edge = |px: i32, py: i32| {
                    let i = py as usize * self.width + px as usize;
                    match plane {
                        Some(p) => Self::plane_bit(p, flat.index[i]) == edge & 1,
                        None if flat.index.is_empty() => flat.rgb[i] == edge_rgb,
                        None => flat.index[i] == edge,
                    }
                };
                raster::flood(w, h, (x, y), |px, py| !is_edge(px, py))
            }
        }
    }

    /// Fills from a pixel, as one stroke. Gives the rectangle to draw again.
    pub fn fill(&mut self, x: i32, y: i32, by: FillBy, ink: Ink) -> Option<Rect> {
        let region = self.fill_region(x, y, by);
        self.stroke("Fill", |p| p.plot_all(&region, ink)).1
    }

    /// Makes the current layer solid in `ink` or clear (CLR), as one step.
    pub fn clear_layer(&mut self, ink: Option<Ink>) -> bool {
        let at = self.current;
        let l = &self.layers[at];
        if l.props.locked {
            return false;
        }
        let ink = match ink {
            Some(i) => match self.resolve(i) {
                Some(r) => Some(r),
                None => return false,
            },
            None => None,
        };
        let edit = self.rewrite(at, |l| {
            match (ink, &mut l.surface) {
                (Some(Ink::Index(c)), Surface::Indexed(v)) => v.fill(c),
                (Some(Ink::Rgb(c)), Surface::Rgb(v)) => v.fill(c),
                _ => {}
            }
            l.mask.fill(if ink.is_some() { 255 } else { 0 });
        });
        self.commit("Clear", vec![edit], at);
        true
    }

    // The history.

    /// An edit that changes the whole of a layer's pixels as `f` does (not yet made).
    fn rewrite(&self, at: usize, f: impl FnOnce(&mut Layer)) -> Edit {
        let mut copy = self.layers[at].clone();
        f(&mut copy);
        let full = copy.full();
        Edit::Pixels { layer: at, before: self.layers[at].copy_block(full), after: copy.copy_block(full) }
    }

    fn apply(&mut self, edit: &Edit, forward: bool) {
        match edit {
            Edit::Pixels { layer, before, after } => self.layers[*layer].put_block(if forward { after } else { before }),
            Edit::Props { layer, before, after } => self.layers[*layer].props = if forward { after.clone() } else { before.clone() },
            Edit::Insert { at, layer } | Edit::Remove { at, layer } => {
                let insert = matches!(edit, Edit::Insert { .. }) == forward;
                if insert {
                    self.layers.insert(*at, (**layer).clone());
                } else {
                    self.layers.remove(*at);
                }
            }
            Edit::Move { from, to } => {
                let (a, b) = if forward { (*from, *to) } else { (*to, *from) };
                let l = self.layers.remove(a);
                self.layers.insert(b, l);
            }
            Edit::Palette { before, after } => self.palette = (**if forward { after } else { before }).clone(),
            Edit::Flash { before, after } => self.flash = if forward { after.clone() } else { before.clone() },
            Edit::Attrs { before, after } => self.cell_attrs = if forward { after.clone() } else { before.clone() },
            Edit::HamRows { .. } | Edit::HamMode { .. } => self.apply_ham(edit, forward),
            Edit::Whole { before, after } => self.apply_whole(if forward { after } else { before }),
            Edit::Grey { layer, before, after } => self.layers[*layer].grey = (if forward { after } else { before }).as_deref().cloned(),
            Edit::Tiles { before, after } => self.put_tile_project(if forward { after } else { before }),
        }
        self.ham_forget_error();
    }

    /// Does the edits, and keeps them as one step named `name`, leaving `current` as the current layer.
    fn commit(&mut self, name: &str, edits: Vec<Edit>, current: usize) {
        if self.tiles.is_some() {
            return self.tile_commit(name, edits, current);
        }
        let before = self.current;
        for e in &edits {
            self.apply(e, true);
        }
        self.current = current.min(self.layers.len() - 1);
        let mut edits = edits;
        if let Some(e) = self.ham_after(&edits) {
            edits.push(e);
        }
        self.history.push(Step { name: name.to_string(), edits, current: (before, self.current) });
    }

    /// The rectangle of the page an edit changes.
    fn touched(&self, edit: &Edit) -> Rect {
        match edit {
            Edit::Pixels { layer, before, .. } => {
                let o = self.layers.get(*layer).map_or((0, 0), |l| l.props.offset);
                before.rect.shifted(o.0, o.1).intersect(self.rect())
            }
            Edit::HamRows { y0, before, .. } => {
                let rows = before.len() / self.width.max(1);
                Rect::new(0, *y0 as i32, self.width as i32, (*y0 + rows) as i32)
            }
            _ => self.rect(),
        }
    }

    /// Takes back the last step. Gives the rectangle of the page that changed (all of it for layer and palette
    /// changes), or none when there was nothing to undo.
    pub fn undo(&mut self) -> Option<Rect> {
        self.drop_stroke();
        let step = self.history.undo.pop()?;
        let mut dirty = Rect::empty();
        for e in step.edits.iter().rev() {
            dirty = dirty.union(self.touched(e));
            self.apply(e, false);
        }
        self.current = step.current.0.min(self.layers.len() - 1);
        self.history.redo.push(step);
        Some(dirty)
    }

    pub fn redo(&mut self) -> Option<Rect> {
        self.drop_stroke();
        let step = self.history.redo.pop()?;
        let mut dirty = Rect::empty();
        for e in &step.edits {
            self.apply(e, true);
            dirty = dirty.union(self.touched(e));
        }
        self.current = step.current.1.min(self.layers.len() - 1);
        self.history.undo.push(step);
        Some(dirty)
    }

    // Layers.

    pub fn select_layer(&mut self, at: usize) {
        if at < self.layers.len() {
            self.current = at;
        }
    }

    fn new_layer_like(&self, name: &str) -> Layer {
        Layer::transparent(self.width, self.height, self.is_indexed(), name)
    }

    /// A new, clear layer above the current one, which becomes the current layer.
    pub fn add_layer(&mut self, name: &str) -> usize {
        let at = self.current + 1;
        let layer = Box::new(self.new_layer_like(name));
        self.commit("New layer", vec![Edit::Insert { at, layer }], at);
        at
    }

    /// A copy of the current layer above it.
    pub fn duplicate_layer(&mut self) -> usize {
        let at = self.current + 1;
        let mut copy = self.layers[self.current].clone();
        copy.props.name = format!("{} copy", copy.props.name);
        self.commit("Duplicate layer", vec![Edit::Insert { at, layer: Box::new(copy) }], at);
        at
    }

    /// Puts a converted picture in as one step: a new layer above the current one, or in place of the current layer
    /// (which keeps its name and settings), and a new palette with it if one is given. One undo takes it all back.
    pub fn import_layer(&mut self, mut layer: Layer, palette: Option<Palette>, replace: bool) -> usize {
        let mut edits = Vec::new();
        if let Some(after) = palette.filter(|p| *p != self.palette) {
            edits.push(Edit::Palette { before: Box::new(self.palette.clone()), after: Box::new(after) });
        }
        let at;
        if replace {
            at = self.current;
            let old = self.layers[at].clone();
            layer.props = Props { offset: (0, 0), ..old.props.clone() };
            edits.push(Edit::Remove { at, layer: Box::new(old) });
        } else {
            at = self.current + 1;
        }
        edits.push(Edit::Insert { at, layer: Box::new(layer) });
        self.commit("Import picture", edits, at);
        at
    }

    /// Puts a layer made elsewhere (a picture placed on the page) in above the current one, as one step with this name.
    pub fn place_layer(&mut self, layer: Layer, name: &str) -> usize {
        let at = self.current + 1;
        self.commit(name, vec![Edit::Insert { at, layer: Box::new(layer) }], at);
        at
    }

    /// Sets a new palette and new pixels for some layers (by place), as one step. Each layer keeps its mask and settings.
    pub fn reduce_to(&mut self, name: &str, palette: Palette, surfaces: Vec<(usize, Surface)>) {
        let mut edits = Vec::new();
        if palette != self.palette {
            edits.push(Edit::Palette { before: Box::new(self.palette.clone()), after: Box::new(palette) });
        }
        for (at, surface) in surfaces {
            edits.push(self.rewrite(at, |l| l.surface = surface));
        }
        self.commit(name, edits, self.current);
    }

    /// Deletes a layer. There is always one left, so the last can't be deleted (false).
    pub fn delete_layer(&mut self, at: usize) -> bool {
        if self.layers.len() < 2 || at >= self.layers.len() {
            return false;
        }
        let layer = Box::new(self.layers[at].clone());
        self.commit("Delete layer", vec![Edit::Remove { at, layer }], at.saturating_sub(1));
        true
    }

    /// Moves a layer from one place in the stack to another (0 is the bottom).
    pub fn move_layer(&mut self, from: usize, to: usize) -> bool {
        if from >= self.layers.len() || to >= self.layers.len() || from == to {
            return false;
        }
        self.commit("Move layer", vec![Edit::Move { from, to }], if self.current == from { to } else { self.current });
        true
    }

    pub fn raise_layer(&mut self, at: usize) -> bool {
        self.move_layer(at, at + 1)
    }

    pub fn lower_layer(&mut self, at: usize) -> bool {
        at > 0 && self.move_layer(at, at - 1)
    }

    /// Changes a layer's name, visibility, locks, opacity, mode or offset: one step.
    pub fn set_props(&mut self, at: usize, props: Props) -> bool {
        if at >= self.layers.len() || self.layers[at].props == props {
            return false;
        }
        let mut props = props;
        props.opacity = props.opacity.min(100);
        let edit = Edit::Props { layer: at, before: self.layers[at].props.clone(), after: props };
        self.commit("Layer properties", vec![edit], self.current);
        true
    }

    /// Hides every layer but one.
    pub fn hide_others(&mut self, keep: usize) {
        let edits = self
            .layers
            .iter()
            .enumerate()
            .filter(|&(i, l)| i != keep && l.props.visible)
            .map(|(i, l)| Edit::Props { layer: i, before: l.props.clone(), after: Props { visible: false, ..l.props.clone() } })
            .collect::<Vec<_>>();
        if !edits.is_empty() {
            self.commit("Hide other layers", edits, self.current);
        }
    }

    pub fn show_all(&mut self) {
        let edits = self
            .layers
            .iter()
            .enumerate()
            .filter(|&(_, l)| !l.props.visible)
            .map(|(i, l)| Edit::Props { layer: i, before: l.props.clone(), after: Props { visible: true, ..l.props.clone() } })
            .collect::<Vec<_>>();
        if !edits.is_empty() {
            self.commit("Show all layers", edits, self.current);
        }
    }

    /// The layers at these places put together as one picture (the lowest first) in the lowest one's pixels. The
    /// lowest counts as solid, as at 100% and Normal.
    fn merged(&self, places: &[usize]) -> Edit {
        let target = places[0];
        let mut slots: Vec<Slot> = places.iter().map(|&i| Slot { layer: &self.layers[i], opacity: self.layers[i].props.opacity, blend: self.layers[i].props.blend }).collect();
        slots[0].opacity = 100;
        slots[0].blend = Blend::Normal;
        let mut matcher = Matcher::new(&self.palette);
        let indexed = self.is_indexed();
        self.rewrite(target, |l| {
            for y in 0..self.height as i32 {
                for x in 0..self.width as i32 {
                    let Some(i) = l.local(x, y) else { continue };
                    match flatten::composite(&slots, &self.palette, x, y) {
                        Some(px) => {
                            let ink = if indexed { Ink::Index(px.index.unwrap_or_else(|| matcher.index(px.rgb))) } else { Ink::Rgb(px.rgb) };
                            l.put(i, ink);
                            l.mask[i] = if indexed { 255 } else { (px.alpha * 255.0).round() as u8 };
                        }
                        None => l.mask[i] = 0,
                    }
                }
            }
        })
    }

    /// The layer joined into the one below it (which keeps its own name and settings): one step. A hidden layer is
    /// simply dropped.
    pub fn merge_down(&mut self, at: usize) -> bool {
        if at == 0 || at >= self.layers.len() {
            return false;
        }
        let mut edits = Vec::new();
        if self.layers[at].props.visible {
            edits.push(self.merged(&[at - 1, at]));
            edits.extend(self.mask_merged(at - 1));
        }
        edits.push(Edit::Remove { at, layer: Box::new(self.layers[at].clone()) });
        self.commit("Merge down", edits, at - 1);
        true
    }

    /// All the visible layers joined into the lowest of them. Hidden layers stay.
    pub fn merge_visible(&mut self) -> bool {
        let seen: Vec<usize> = (0..self.layers.len()).filter(|&i| self.layers[i].props.visible).collect();
        if seen.len() < 2 {
            return false;
        }
        let mut edits = vec![self.merged(&seen)];
        edits.extend(self.mask_merged(seen[0]));
        for &i in seen[1..].iter().rev() {
            edits.push(Edit::Remove { at: i, layer: Box::new(self.layers[i].clone()) });
        }
        self.commit("Merge visible", edits, seen[0]);
        true
    }

    /// Everything seen made into one layer, the hidden layers dropped.
    pub fn flatten_image(&mut self) -> bool {
        if self.layers.len() < 2 {
            return false;
        }
        let seen: Vec<usize> = (0..self.layers.len()).filter(|&i| self.layers[i].props.visible).collect();
        let mut edits = Vec::new();
        let keep = if seen.is_empty() { 0 } else { seen[0] };
        if seen.len() >= 2 {
            edits.push(self.merged(&seen));
            edits.extend(self.mask_merged(keep));
        } else {
            // A layer left alone keeps what its mask hid hidden, as pixels.
            edits.extend(self.mask_baked(keep));
        }
        for i in (0..self.layers.len()).rev() {
            if i != keep {
                edits.push(Edit::Remove { at: i, layer: Box::new(self.layers[i].clone()) });
            }
        }
        // The one left is whole and plain, whatever it was.
        let plain = Props { visible: true, opacity: 100, blend: Blend::Normal, ..self.layers[keep].props.clone() };
        if plain != self.layers[keep].props {
            edits.push(Edit::Props { layer: keep, before: self.layers[keep].props.clone(), after: plain });
        }
        self.commit("Flatten image", edits, 0);
        true
    }

    // The palette and cells.

    /// Changes the palette by `f`, as one step (if it changed anything).
    pub fn edit_palette(&mut self, name: &str, f: impl FnOnce(&mut Palette)) -> bool {
        let mut after = self.palette.clone();
        f(&mut after);
        if after == self.palette {
            return false;
        }
        self.commit(name, vec![Edit::Palette { before: Box::new(self.palette.clone()), after: Box::new(after) }], self.current);
        true
    }

    /// Swaps two colours of the palette and, to keep the picture as it looks, the pixels that use them.
    pub fn exchange_colours(&mut self, a: u8, b: u8) -> bool {
        let mut after = self.palette.clone();
        if !after.exchange(a, b) {
            return false;
        }
        let mut edits = vec![];
        edits.push(Edit::Palette { before: Box::new(self.palette.clone()), after: Box::new(after) });
        if self.is_indexed() {
            for i in 0..self.layers.len() {
                edits.push(self.rewrite(i, |l| {
                    if let Surface::Indexed(v) = &mut l.surface {
                        for p in v {
                            if *p == a {
                                *p = b;
                            } else if *p == b {
                                *p = a;
                            }
                        }
                    }
                }));
            }
        }
        self.commit("Exchange colours", edits, self.current);
        true
    }

    // The bitplanes.

    /// Changes the index of every pixel of the current layer that has paint on it, by `f`, as one step. False when
    /// the layer is locked, isn't indexed, or nothing would change.
    fn change_indexes(&mut self, name: &str, f: impl Fn(u8) -> u8) -> bool {
        let at = self.current;
        let layer = &self.layers[at];
        if layer.props.locked {
            return false;
        }
        let Surface::Indexed(old) = &layer.surface else { return false };
        if !old.iter().zip(&layer.mask).any(|(&v, &m)| m > 0 && f(v) != v) {
            return false;
        }
        let edit = self.rewrite(at, |l| {
            if let Surface::Indexed(v) = &mut l.surface {
                for (p, &m) in v.iter_mut().zip(&l.mask) {
                    if m > 0 {
                        *p = f(*p);
                    }
                }
            }
        });
        self.commit(name, vec![edit], at);
        true
    }

    fn plane_ok(&self, plane: u8) -> bool {
        plane < self.plane_count()
    }

    /// Clears one bitplane of the current layer: that bit becomes 0 in every pixel.
    pub fn clear_plane(&mut self, plane: u8) -> bool {
        self.plane_ok(plane) && self.change_indexes("Clear bitplane", |v| v & !(1 << plane))
    }

    /// Inverts one bitplane of the current layer.
    pub fn invert_plane(&mut self, plane: u8) -> bool {
        self.plane_ok(plane) && self.change_indexes("Invert bitplane", |v| v ^ (1 << plane))
    }

    /// Copies one bitplane of the current layer over another.
    pub fn copy_plane(&mut self, from: u8, to: u8) -> bool {
        self.plane_ok(from) && self.plane_ok(to) && from != to && self.change_indexes("Copy bitplane", |v| (v & !(1 << to)) | (Self::plane_bit(from, v) << to))
    }

    /// The index with the bits `a` and `b` changed over.
    fn swap_bits(v: u8, a: u8, b: u8) -> u8 {
        let (x, y) = (Self::plane_bit(a, v), Self::plane_bit(b, v));
        (v & !(1 << a) & !(1 << b)) | (x << b) | (y << a)
    }

    /// Swaps two bitplanes of every layer. The palette's colours move with them, so that the picture looks the same,
    /// unless a colour is locked or the palette isn't a whole number of planes long; then only the pixels move. Gives
    /// whether the palette moved too, or None if nothing was done.
    pub fn swap_planes(&mut self, a: u8, b: u8) -> Option<bool> {
        if !self.plane_ok(a) || !self.plane_ok(b) || a == b {
            return None;
        }
        let mut edits = Vec::new();
        let mut after = self.palette.clone();
        let whole = self.palette.len() == 1usize << self.plane_count();
        let moved = whole && (0..self.palette.len()).all(|i| after.set(Self::swap_bits(i as u8, a, b), self.palette.get(i as u8)));
        if moved {
            edits.push(Edit::Palette { before: Box::new(self.palette.clone()), after: Box::new(after) });
        }
        for i in 0..self.layers.len() {
            if matches!(self.layers[i].surface, Surface::Indexed(_)) {
                edits.push(self.rewrite(i, |l| {
                    if let Surface::Indexed(v) = &mut l.surface {
                        for p in v {
                            *p = Self::swap_bits(*p, a, b);
                        }
                    }
                }));
            }
        }
        self.commit("Swap bitplanes", edits, self.current);
        Some(moved)
    }

    /// Sets a cell's FLASH (for the formats that have it).
    pub fn set_flash(&mut self, cell: usize, on: bool) -> bool {
        if cell >= self.flash.len() || self.flash[cell] == on {
            return false;
        }
        let before = self.flash.clone();
        let mut after = before.clone();
        after[cell] = on;
        self.commit("Flash", vec![Edit::Flash { before, after }], self.current);
        true
    }

    /// What is seen, as a whole.
    pub fn flatten(&self) -> Flat {
        flatten::flatten(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;

    fn small() -> Page {
        Page::new(Format::custom(16, 12, 8))
    }

    fn seen(p: &Page, x: i32, y: i32) -> u8 {
        p.flatten().index[y as usize * p.width + x as usize]
    }

    #[test]
    fn a_new_page_has_one_solid_layer() {
        let p = small();
        assert_eq!(p.layers.len(), 1);
        assert!(p.layers[0].mask.iter().all(|&m| m == 255));
        assert_eq!(seen(&p, 3, 3), 0);
        assert_eq!(p.aspect, p.format.aspect);
    }

    #[test]
    fn painting_goes_on_the_current_layer_only() {
        let mut p = small();
        p.add_layer("top");
        let (n, rect) = p.stroke("Dots", |p| p.plot_all(&[(1, 1), (2, 1)], Ink::Index(3)));
        assert_eq!(n, 2);
        assert_eq!(rect, Some(Rect::new(1, 1, 3, 2)));
        assert_eq!(p.layers[0].ink_at(1, 1), Some(Ink::Index(0)));
        assert_eq!(p.layers[1].ink_at(1, 1), Some(Ink::Index(3)));
        assert_eq!(p.layers[1].ink_at(0, 0), None);
        assert_eq!(seen(&p, 1, 1), 3);
    }

    #[test]
    fn nothing_paints_outside_a_stroke_or_the_page_or_the_palette() {
        let mut p = small();
        assert!(!p.plot(1, 1, Ink::Index(1)));
        p.begin_stroke("x");
        assert!(!p.plot(-1, 0, Ink::Index(1)));
        assert!(!p.plot(16, 0, Ink::Index(1)));
        assert!(!p.plot(0, 12, Ink::Index(1)));
        assert!(!p.plot(0, 0, Ink::Index(8)));
        assert!(p.plot(0, 0, Ink::Index(7)));
        // A colour on an indexed page is the nearest in the palette.
        let nearest = p.palette.nearest([255, 255, 255]);
        assert!(p.plot(1, 0, Ink::Rgb([255, 255, 255])));
        p.end_stroke();
        assert_eq!(seen(&p, 1, 0), nearest);
    }

    #[test]
    fn a_locked_layer_refuses_paint() {
        let mut p = small();
        let mut props = p.layers[0].props.clone();
        props.locked = true;
        assert!(p.set_props(0, props));
        let (n, rect) = p.stroke("x", |p| p.plot_all(&[(1, 1)], Ink::Index(2)));
        assert_eq!((n, rect), (0, None));
        assert!(!p.clear_layer(None));
        assert_eq!(seen(&p, 1, 1), 0);
    }

    #[test]
    fn locked_transparency_paints_only_where_there_are_pixels() {
        let mut p = small();
        p.add_layer("top");
        p.stroke("a", |p| p.plot_all(&[(2, 2)], Ink::Index(1)));
        let mut props = p.layers[1].props.clone();
        props.lock_transparency = true;
        p.set_props(1, props);
        let (n, _) = p.stroke("b", |p| p.plot_all(&[(2, 2), (3, 3)], Ink::Index(5)));
        assert_eq!(n, 1);
        assert_eq!(p.layers[1].ink_at(2, 2), Some(Ink::Index(5)));
        assert_eq!(p.layers[1].ink_at(3, 3), None);
        // Nor can it be erased.
        p.begin_stroke("c");
        assert!(!p.erase(2, 2));
        p.end_stroke();
    }

    #[test]
    fn erasing_clears_the_mask_not_a_colour() {
        let mut p = small();
        p.add_layer("top");
        p.stroke("a", |p| p.plot_all(&[(2, 2)], Ink::Index(0)));
        assert_eq!(p.layers[1].ink_at(2, 2), Some(Ink::Index(0)));
        p.stroke("e", |p| p.erase(2, 2));
        assert_eq!(p.layers[1].ink_at(2, 2), None);
        p.undo();
        assert_eq!(p.layers[1].ink_at(2, 2), Some(Ink::Index(0)));
    }

    #[test]
    fn undo_and_redo_restore_pixels_exactly() {
        let mut p = small();
        let start = p.layers.clone();
        p.stroke("one", |p| p.plot_all(&raster::line((0, 0), (10, 5)), Ink::Index(2)));
        let one = p.layers.clone();
        p.stroke("two", |p| p.plot_shape(&raster::circle((8, 6), 4), Style::Both, Ink::Index(3), Ink::Index(4)));
        let two = p.layers.clone();
        assert_eq!(p.undo_names(), vec!["one", "two"]);
        let r = p.undo().unwrap();
        assert!(r.width() <= 9 && r.height() <= 9);
        assert_eq!(p.layers, one);
        assert!(p.undo().is_some());
        assert_eq!(p.layers, start);
        assert!(p.undo().is_none());
        assert!(p.redo().is_some());
        assert_eq!(p.layers, one);
        assert!(p.redo().is_some());
        assert_eq!(p.layers, two);
        assert!(p.redo().is_none());
        // A new stroke drops what could be redone.
        p.undo();
        p.stroke("three", |p| p.plot_all(&[(0, 0)], Ink::Index(6)));
        assert!(!p.can_redo());
    }

    #[test]
    fn a_stroke_keeps_only_the_rectangle_that_changed() {
        let mut p = Page::new(Format::custom(320, 256, 16));
        p.stroke("dot", |p| p.plot_all(&[(100, 100), (101, 101)], Ink::Index(1)));
        let bytes = p.history.bytes();
        assert!(bytes < 4000, "{bytes}");
    }

    #[test]
    fn undo_is_bounded_by_memory() {
        let mut p = Page::new(Format::custom(64, 64, 8));
        p.set_undo_budget(20_000);
        for k in 0..200 {
            p.stroke("s", |p| p.plot_all(&raster::rectangle((0, 0), (40, 40)).fill, Ink::Index(1 + (k % 6) as u8)));
        }
        assert!(p.undo_names().len() < 200);
        assert!(!p.undo_names().is_empty());
        assert!(p.history.bytes() <= 20_000 + 16_000);
    }

    #[test]
    fn layer_operations_undo_and_redo() {
        let mut p = small();
        p.stroke("a", |p| p.plot_all(&[(1, 1)], Ink::Index(1)));
        let l0 = p.layers.clone();
        p.add_layer("two");
        p.stroke("b", |p| p.plot_all(&[(2, 2)], Ink::Index(2)));
        p.duplicate_layer();
        assert_eq!(p.layers.len(), 3);
        assert_eq!(p.current, 2);
        let three = p.layers.clone();
        assert!(p.move_layer(2, 0));
        assert_eq!(p.layers[0].props.name, "two copy");
        let moved = p.layers.clone();
        let mut props = p.layers[1].props.clone();
        props.opacity = 40;
        props.blend = Blend::Multiply;
        props.name = "renamed".into();
        p.set_props(1, props);
        assert!(p.merge_down(1));
        assert_eq!(p.layers.len(), 2);
        assert!(p.delete_layer(1));
        assert_eq!(p.layers.len(), 1);
        assert!(!p.delete_layer(0));
        p.undo();
        p.undo();
        assert_eq!(p.layers.len(), 3);
        assert_eq!(p.layers[1].props.opacity, 40);
        p.undo();
        assert_eq!(p.layers, moved);
        p.undo();
        assert_eq!(p.layers, three);
        p.undo();
        p.undo();
        p.undo();
        assert_eq!(p.layers, l0);
        assert_eq!(p.current, 0);
        for _ in 0..7 {
            assert!(p.redo().is_some());
        }
        assert_eq!(p.layers.len(), 1);
        assert_eq!(p.layers[0].props.name, "two copy");
    }

    #[test]
    fn merging_down_puts_the_upper_on_the_lower() {
        let mut p = small();
        p.add_layer("top");
        p.stroke("a", |p| p.plot_all(&[(2, 2), (3, 2)], Ink::Index(5)));
        assert!(p.merge_down(1));
        assert_eq!(p.layers.len(), 1);
        assert_eq!(p.layers[0].ink_at(2, 2), Some(Ink::Index(5)));
        assert_eq!(p.layers[0].ink_at(4, 2), Some(Ink::Index(0)));
        assert_eq!(p.layers[0].props.name, "Background");
        p.undo();
        assert_eq!(p.layers.len(), 2);
        assert_eq!(p.layers[0].ink_at(2, 2), Some(Ink::Index(0)));
        assert_eq!(p.current, 1);
    }

    #[test]
    fn merge_visible_and_flatten_image() {
        let mut p = small();
        p.add_layer("b");
        p.stroke("x", |p| p.plot_all(&[(1, 1)], Ink::Index(2)));
        p.add_layer("c");
        p.stroke("y", |p| p.plot_all(&[(2, 1)], Ink::Index(3)));
        p.add_layer("hidden");
        p.stroke("z", |p| p.plot_all(&[(3, 1)], Ink::Index(4)));
        let mut props = p.layers[3].props.clone();
        props.visible = false;
        p.set_props(3, props);
        assert!(p.merge_visible());
        assert_eq!(p.layers.len(), 2);
        assert_eq!((seen(&p, 1, 1), seen(&p, 2, 1), seen(&p, 3, 1)), (2, 3, 0));
        assert!(p.flatten_image());
        assert_eq!(p.layers.len(), 1);
        assert!(p.layers[0].props.visible);
        p.undo();
        assert_eq!(p.layers.len(), 2);
        p.undo();
        assert_eq!(p.layers.len(), 4);
        assert!(!p.layers[3].props.visible);
    }

    #[test]
    fn hide_others_and_show_all() {
        let mut p = small();
        p.add_layer("b");
        p.add_layer("c");
        p.hide_others(1);
        assert_eq!(p.layers.iter().map(|l| l.props.visible).collect::<Vec<_>>(), vec![false, true, false]);
        p.show_all();
        assert!(p.layers.iter().all(|l| l.props.visible));
        p.undo();
        assert!(!p.layers[0].props.visible);
    }

    #[test]
    fn fill_stops_at_edges_by_layer_and_by_what_is_seen() {
        let mut p = small();
        // A wall on the bottom layer down column 8.
        p.stroke("wall", |p| p.plot_all(&raster::line((8, 0), (8, 11)), Ink::Index(1)));
        p.add_layer("top");
        // On the empty top layer, a fill by layer takes the whole layer, wall or not.
        assert_eq!(p.fill_region(2, 2, FillBy::Layer).len(), 16 * 12);
        // By what's seen it stops at the wall.
        let left = p.fill_region(2, 2, FillBy::Seen);
        assert_eq!(left.len(), 8 * 12);
        assert!(left.iter().all(|&(x, _)| x < 8));
        // Border: the same, stopping at the colour of the wall.
        assert_eq!(p.fill_region(2, 2, FillBy::Border(1)).len(), 8 * 12);
        assert!(p.fill_region(8, 2, FillBy::Border(1)).is_empty());
        // Painting the fill puts it on the current layer only.
        p.fill(2, 2, FillBy::Seen, Ink::Index(4));
        assert_eq!(p.layers[1].ink_at(2, 2), Some(Ink::Index(4)));
        assert_eq!(p.layers[1].ink_at(12, 2), None);
        assert_eq!(p.layers[0].ink_at(2, 2), Some(Ink::Index(0)));
        // And on the top layer now, a fill by layer stops at the edge of what's painted there.
        assert_eq!(p.fill_region(12, 2, FillBy::Layer).len(), 16 * 12 - 8 * 12);
    }

    #[test]
    fn palette_edits_and_exchange_are_undoable() {
        let mut p = small();
        p.stroke("a", |p| p.plot_all(&[(1, 1)], Ink::Index(1)));
        let (c1, c2) = (p.palette.get(1), p.palette.get(2));
        assert!(p.edit_palette("Palette", |pal| {
            pal.set(3, [1, 2, 3]);
        }));
        assert!(!p.edit_palette("Palette", |_| {}));
        assert!(p.exchange_colours(1, 2));
        assert_eq!((p.palette.get(1), p.palette.get(2)), (c2, c1));
        // The pixel still looks the same: it now uses the other index.
        assert_eq!(seen(&p, 1, 1), 2);
        assert_eq!(p.flatten().rgb[16 + 1], c1);
        p.undo();
        assert_eq!(seen(&p, 1, 1), 1);
        assert_eq!(p.palette.get(1), c1);
        p.undo();
        assert_ne!(p.palette.get(3), [1, 2, 3]);
    }

    #[test]
    fn cancelling_a_stroke_puts_the_layer_back() {
        let mut p = small();
        let before = p.layers.clone();
        p.begin_stroke("x");
        p.plot_all(&[(1, 1), (2, 2)], Ink::Index(3));
        p.cancel_stroke();
        assert_eq!(p.layers, before);
        assert!(!p.can_undo());
    }

    #[test]
    fn offset_layers_paint_and_undo_in_their_own_places() {
        let mut p = small();
        p.add_layer("moved");
        let mut props = p.layers[1].props.clone();
        props.offset = (4, 2);
        p.set_props(1, props);
        let (_, rect) = p.stroke("x", |p| p.plot_all(&[(5, 3), (0, 0)], Ink::Index(2)));
        // (0, 0) of the page is outside the moved layer, so it isn't painted.
        assert_eq!(rect, Some(Rect::new(5, 3, 6, 4)));
        assert_eq!(p.layers[1].ink_at(5, 3), Some(Ink::Index(2)));
        assert_eq!(seen(&p, 5, 3), 2);
        p.undo();
        assert_eq!(seen(&p, 5, 3), 0);
    }

    #[test]
    fn rgb_pages_paint_colours() {
        let mut f = Format::custom(8, 8, 8);
        f.kind = format::Kind::TrueColour;
        let mut p = Page::new(f);
        assert!(p.plot_in_stroke(1, 1, Ink::Rgb([10, 20, 30])));
        assert_eq!(p.layers[0].ink_at(1, 1), Some(Ink::Rgb([10, 20, 30])));
        p.stroke("i", |p| p.plot(2, 2, Ink::Index(1)));
        assert_eq!(p.layers[0].ink_at(2, 2), Some(Ink::Rgb(p.palette.get(1))));
    }

    impl Page {
        fn plot_in_stroke(&mut self, x: i32, y: i32, ink: Ink) -> bool {
            self.stroke("t", |p| p.plot(x, y, ink)).0
        }
    }

    #[test]
    fn flash_is_kept_and_undone() {
        let mut p = Page::new(format::preset("zx-spectrum").unwrap());
        assert_eq!(p.flash.len(), 768);
        assert!(p.set_flash(5, true));
        assert!(p.flash[5]);
        assert!(!p.set_flash(5, true));
        p.undo();
        assert!(!p.flash[5]);
    }

    #[test]
    fn the_spectrum_clash_rule_applies_to_what_is_seen_on_a_stroke() {
        let mut p = Page::new(format::preset("zx-spectrum").unwrap());
        // Paper white (7 is white in the palette), ink black in a cell, then a stroke across the cell in red.
        p.stroke("fill", |p| p.plot_all(&raster::rectangle((0, 0), (7, 7)).fill, Ink::Index(7)));
        p.stroke("a", |p| p.plot_all(&raster::line((0, 0), (7, 0)), Ink::Index(0)));
        // A third colour in the same cell: red (2). The cell takes it, the less used colour gives way.
        p.stroke("b", |p| p.plot_all(&raster::line((0, 3), (7, 3)), Ink::Index(2)));
        let f = p.flatten();
        let mut colours: Vec<u8> = (0..8).flat_map(|y| (0..8).map(move |x| (x, y))).map(|(x, y)| f.index[y * 256 + x]).collect();
        colours.sort();
        colours.dedup();
        assert_eq!(colours.len(), 2, "{colours:?}");
        assert!(colours.contains(&2));
        // The next cell is untouched.
        assert_eq!(f.index[8], 0);
        p.undo();
        let f = p.flatten();
        assert_eq!(f.index[3 * 256], 7);
        assert_eq!(f.index[0], 0);
    }
}

//! What a person does to a picture in Paint, with no screen: the tool in hand, the colours, the brush, and the
//! gestures that make a stroke (press, drag, release) turned into pixels through `raster` and `Page`. The tab in
//! `paint_host` feeds it the mouse and keys and draws what it says; everything here can be tested with plain calls.

use super::aids::{Adjust, Aids, Image, TextEdit, Turned};
mod brushing;
mod cell_edit;
mod cells;
mod selecting;

pub use brushing::BrushOp;
pub use cell_edit::CellEdit;
use cell_edit::print_paper;
pub use selecting::SelectAids;

use super::brush::{CBrush, PaintMode, Spacing};
use super::flatten;
use super::format::Format;
use super::page::{FillBy, Ink, Page, Props, Rect};
use super::palette::{Rgb, starting_colours};
use super::raster::{self, Brush, Pt, Style};
use super::text;
use super::select::Selection;
use super::transform::Floating;
use crate::i18n::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// The tools in the Toolbox. Those with halves carry which half (outline or filled, or both with Alt).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Dotted,
    Continuous,
    FilledFreehand(Style),
    Line,
    Curve,
    Fill,
    Rectangle(Style),
    Circle(Style),
    Ellipse(Style),
    Polygon(Style),
    Eyedropper,
    Text,
    /// The Brush Selector: a rectangle, or (true) a polygon, taken up as a brush.
    PickBrush(bool),
    /// A selection: painting stays inside it.
    Select(SelectShape),
    Airbrush,
    /// Paints a cell's colours: INK with the left button, PAPER with the right (only on a picture with cells).
    CellColours,
}

/// The shapes a selection is made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectShape {
    Rectangle,
    Ellipse,
    Lasso,
    /// The magic wand: by colour index, joined or everywhere.
    Wand,
}

impl Tool {
    /// The tool's name, as the title of its step in the history.
    pub fn step_name(self) -> &'static str {
        match self {
            Tool::Dotted => tr("Dotted freehand"),
            Tool::Continuous => tr("Freehand"),
            Tool::FilledFreehand(Style::Outline) => tr("Freehand shape"),
            Tool::FilledFreehand(Style::Filled) => tr("Filled freehand shape"),
            Tool::FilledFreehand(Style::Both) => tr("Filled and outlined freehand shape"),
            Tool::Line => tr("Line"),
            Tool::Curve => tr("Curve"),
            Tool::Fill => tr("Fill"),
            Tool::Rectangle(Style::Outline) => tr("Rectangle"),
            Tool::Rectangle(Style::Filled) => tr("Filled rectangle"),
            Tool::Rectangle(Style::Both) => tr("Filled and outlined rectangle"),
            Tool::Circle(Style::Outline) => tr("Circle"),
            Tool::Circle(Style::Filled) => tr("Filled circle"),
            Tool::Circle(Style::Both) => tr("Filled and outlined circle"),
            Tool::Ellipse(Style::Outline) => tr("Ellipse"),
            Tool::Ellipse(Style::Filled) => tr("Filled ellipse"),
            Tool::Ellipse(Style::Both) => tr("Filled and outlined ellipse"),
            Tool::Polygon(Style::Outline) => tr("Polygon"),
            Tool::Polygon(Style::Filled) => tr("Filled polygon"),
            Tool::Polygon(Style::Both) => tr("Filled and outlined polygon"),
            Tool::Eyedropper => tr("Pick a colour"),
            Tool::Text => tr("Text"),
            Tool::PickBrush(false) => tr("Pick up a brush"),
            Tool::PickBrush(true) => tr("Pick up a brush by its outline"),
            Tool::Select(SelectShape::Rectangle) => tr("Select a rectangle"),
            Tool::Select(SelectShape::Ellipse) => tr("Select an ellipse"),
            Tool::Select(SelectShape::Lasso) => tr("Select with the lasso"),
            Tool::Select(SelectShape::Wand) => tr("Select with the wand"),
            Tool::Airbrush => tr("Airbrush"),
            Tool::CellColours => tr("Paint cell colours"),
        }
    }
}

// ---------- Brushes ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushShape {
    Round,
    Square,
    /// Three separate pixels at the corners of a triangle.
    Dots3,
    /// Five separate pixels: the corners and the middle.
    Dots5,
}

/// The ten brushes of the block at the top of the Toolbox, with the size each starts at. The first is one pixel.
pub const BUILT_IN: [(BrushShape, i32); 10] = [(BrushShape::Square, 1), (BrushShape::Square, 2), (BrushShape::Square, 4), (BrushShape::Square, 8), (BrushShape::Round, 3), (BrushShape::Round, 5), (BrushShape::Round, 8), (BrushShape::Round, 12), (BrushShape::Dots3, 3), (BrushShape::Dots5, 5)];

pub const MOST_BRUSH: i32 = 100;

/// A built-in brush at a size.
pub fn brush_of(shape: BrushShape, size: i32) -> Brush {
    let s = size.clamp(1, MOST_BRUSH);
    match shape {
        BrushShape::Square => Brush::square(s),
        BrushShape::Round => Brush::round(s),
        BrushShape::Dots3 | BrushShape::Dots5 => {
            let at = |i: i32| ((s - 1) * i) / 2;
            let dots: Vec<Pt> = if shape == BrushShape::Dots3 { vec![(at(0), at(2)), (at(1), at(0)), (at(2), at(2))] } else { vec![(at(0), at(0)), (at(2), at(0)), (at(1), at(1)), (at(0), at(2)), (at(2), at(2))] };
            let mut mask = vec![false; (s * s) as usize];
            for (x, y) in dots {
                mask[(y * s + x) as usize] = true;
            }
            Brush { width: s, height: s, mask, handle: ((s - 1) / 2, (s - 1) / 2) }
        }
    }
}

// ---------- The view ----------

/// The Magnify button's three states: off, waiting for a click to say where, and split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Magnify {
    Off,
    Picking,
    On,
}

/// The magnifications `<` and `>` step through.
pub const ZOOMS: [f32; 14] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 24.0, 32.0, 48.0];

/// What is shown of the page and which panels are about.
#[derive(Clone, Debug)]
pub struct View {
    /// Screen pixels to a picture pixel's height.
    pub zoom: f32,
    /// Where the page's top left corner is, from the top left of the canvas.
    pub pan: (f32, f32),
    /// Fit the page to the canvas at the next draw.
    pub fit: bool,
    pub magnify: Magnify,
    pub mag_zoom: f32,
    pub mag_centre: Pt,
    pub toolbox_hidden: bool,
    pub title_hidden: bool,
    pub layers_open: bool,
    pub history_open: bool,
    /// The whole page, with nothing over it (the `S` key), until a key is pressed.
    pub show_page: bool,
    pub arrow_cursor: bool,
    /// The cells' edges drawn faintly on the page (pictures with cells), and the cells a stroke would recolour outlined.
    pub cell_grid: bool,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 2.0, pan: (0.0, 0.0), fit: true, magnify: Magnify::Off, mag_zoom: 8.0, mag_centre: (0, 0), toolbox_hidden: false, title_hidden: false, layers_open: false, history_open: false, show_page: false, arrow_cursor: false, cell_grid: false }
    }
}

fn step_zoom(now: f32, up: bool) -> f32 {
    if up { ZOOMS.iter().copied().find(|&z| z > now + 0.01).unwrap_or(ZOOMS[ZOOMS.len() - 1]) } else { ZOOMS.iter().rev().copied().find(|&z| z < now - 0.01).unwrap_or(ZOOMS[0]) }
}

impl View {
    pub fn zoom_step(&mut self, up: bool) {
        self.zoom = step_zoom(self.zoom, up);
    }

    pub fn mag_step(&mut self, up: bool) {
        self.mag_zoom = step_zoom(self.mag_zoom, up);
    }

    /// F10: the Toolbox and the Title Bar together, and the panels that go with the Toolbox.
    pub fn toggle_toolbox(&mut self) {
        self.toolbox_hidden = !self.toolbox_hidden;
        self.title_hidden = self.toolbox_hidden;
    }

    /// Shift+F10: every panel away, or all back if all are away.
    pub fn toggle_all_panels(&mut self) {
        let hide = !(self.toolbox_hidden && self.title_hidden);
        self.toolbox_hidden = hide;
        self.title_hidden = hide;
    }
}

// ---------- The gestures ----------

#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Idle,
    /// Painting with the brush as the pointer moves (a stroke is open), or collecting a shape's outline.
    Freehand {
        button: Button,
        first: Pt,
        last: Pt,
        path: Vec<Pt>,
        axis: Option<bool>,
    },
    /// A line or shape being pulled out between two points.
    Drag {
        button: Button,
        start: Pt,
        cur: Pt,
        traces: bool,
        mods: Mods,
    },
    /// The curve's line is placed; the bend follows the pointer until it is fixed.
    Bend {
        button: Button,
        a: Pt,
        b: Pt,
        bend: Pt,
    },
    Polygon {
        button: Button,
        corners: Vec<Pt>,
        cur: Pt,
    },
    /// Painting cell colours: the last point the pointer was at.
    Cells {
        button: Button,
        last: Pt,
    },
    /// Dragging out a brush's size (the cursor says SIZE).
    Sizing {
        start: Pt,
        cur: Pt,
    },
    /// An ellipse being turned about its centre: by moving the mouse after its size is set (the click then sets it), or
    /// by dragging its handle. `from` is the bearing of the pointer that counts as the turn's start.
    Turn {
        button: Button,
        centre: Pt,
        rx: i32,
        ry: i32,
        angle: f32,
        from: f32,
        by_drag: bool,
    },
}

/// Things a key asks of the screen rather than the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Magnify,
    ZoomIn,
    ZoomOut,
    Coords,
    ShowPage,
    CentreHere,
    FillType,
    Layers,
    NotYet,
    FontBox,
    GridBox,
    SymmetryBox,
}

/// What the page looks like painted, as lists of pixels in the order they go on, each in the colour it takes.
pub type Paint = Vec<(Vec<Pt>, Ink)>;

pub struct Editor {
    pub page: Page,
    pub fg: u8,
    pub bg: u8,
    /// Colours chosen outside the palette, for a picture that can show any (HAM in colour, true colour); None paints
    /// with `fg` and `bg`.
    pub fg_rgb: Option<Rgb>,
    pub bg_rgb: Option<Rgb>,
    /// The colours chosen outside the palette lately, newest first.
    pub recent_rgb: Vec<Rgb>,
    pub tool: Tool,
    /// The tool to go back to once a colour is picked.
    pub before_pick: Tool,
    /// The tool to go back to when the Paint cell colours tool is put down.
    pub before_cells: Tool,
    /// Which of a multicolour cell's three colours the cell colours tool paints: 1, 2 or 3 (the bit pairs 01, 10, 11).
    pub cell_slot: usize,
    pub brush_index: usize,
    pub brush_size: i32,
    /// What the left and right buttons paint on a bitplane: 1 (set) and 0 (clear) to start with.
    pub plane_fg: u8,
    pub plane_bg: u8,
    /// Waiting for a drag on the page to set the brush's size.
    pub sizing: bool,
    /// Whether a fill takes what is seen rather than what is on this layer.
    pub fill_seen: bool,
    /// Dither painting: the pattern that mixes the foreground and background colours (`paint::dither`).
    pub dither: super::dither::Dither,
    pub gesture: Gesture,
    /// How near the first corner a click closes a polygon, in picture pixels (the screen sets it from its zoom).
    pub snap: i32,
    /// Round shapes look round on pixels that aren't square.
    pub be_square: bool,
    pub view: View,
    revision: u64,
    saved: u64,
    refresh: Option<Rect>,
    refresh_everything: bool,
    /// The last `u` was an undo, so the next is a redo.
    undone_by_u: bool,
    stroke_open: bool,
    /// Where the pointer last was, for what follows it (a polygon's rubber band).
    pub pointer: Pt,
    /// Where the coordinates count from while a button is down.
    pub origin: Option<Pt>,
    /// The grid, symmetry, text and the ellipse's turning (`paint::aids`).
    pub aids: Aids,
    /// The brush in hand when it isn't one of the ten built in (picked up, pasted or loaded).
    pub custom: Option<CBrush>,
    /// The custom brush as it was picked up, which Restore returns to.
    pub original: Option<CBrush>,
    /// The hidden spare brush.
    pub spare: Option<CBrush>,
    pub mode: PaintMode,
    /// A brush's see-through colour is its corners' when they are all one colour, rather than the background.
    pub auto_transp: bool,
    pub spacing: Spacing,
    /// The airbrush's radius, and how many dots it sprays each time.
    pub nozzle: i32,
    pub flow: i32,
    /// How far a bend moves the brush's middle, in pixels.
    pub bend: i32,
    rng: u64,
    pub selection: Option<Selection>,
    /// The magic wand takes only pixels joined to the one clicked.
    pub wand_contiguous: bool,
    /// The wand's tolerance, the lasso's points, nudging and the mask's inks (`editor::selecting`).
    pub select_aids: SelectAids,
    /// Free transform: the pixels held with their handles.
    pub float: Option<Floating>,
    /// When the transform in hand is a picture just placed (Layer, Place a picture): keeping it makes a layer of it.
    pub placed: Option<PlacedPicture>,
    /// The brush held still (its top left corner here) while a click chooses its handle.
    pub placing: Option<Pt>,
    /// What the clipboard last took: the exact brush and the picture that went to the system's clipboard.
    clip: Option<(CBrush, Vec<u8>)>,
    /// The Spectrum screen designer's ways with cells: the Select cells tool, cells copied, and FLASH (`cell_edit`).
    pub cell_edit: CellEdit,
}

/// A picture placed on the page, held in Free transform: Enter or a click outside keeps it as a new layer, Esc takes it
/// away again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedPicture {
    /// The new layer's name (the file's).
    pub name: String,
}

/// The first 32 colours of Paint's own palette, and more in the same style for pictures with more colours.
pub fn default_palette(n: usize) -> Vec<Rgb> {
    let hsv = |h: f32, s: f32, v: f32| -> Rgb {
        let k = |n: f32| {
            let x = (n + h / 60.0) % 6.0;
            v - v * s * x.min(4.0 - x).clamp(0.0, 1.0)
        };
        [k(5.0), k(3.0), k(1.0)].map(|c| (c * 255.0).round() as u8)
    };
    let mut base: Vec<Rgb> = vec![[24, 26, 40], [250, 250, 245], [66, 68, 80], [118, 120, 132], [170, 172, 180], [214, 216, 220]];
    for k in 0..12 {
        let hue = k as f32 * 30.0;
        base.push(hsv(hue, 0.75, 0.95));
        base.push(hsv(hue, 0.85, 0.55));
    }
    base.push([236, 188, 150]);
    base.push([110, 70, 45]);
    debug_assert_eq!(base.len(), 32);
    if n <= 32 {
        let n = n.max(2);
        return (0..n).map(|i| base[(i * 31 + (n - 1) / 2) / (n - 1)]).collect();
    }
    let mut out = base;
    for k in 32..n {
        let hue = (k - 32) as f32 * 137.5;
        out.push(hsv(hue % 360.0, 0.55 + 0.1 * ((k % 4) as f32), 0.35 + 0.6 * ((k % 5) as f32 / 4.0)));
    }
    out
}

/// The palette a new picture of a format starts with: Paint's own where the machine doesn't fix its colours.
pub fn palette_for(format: &Format) -> super::palette::Palette {
    let mut palette = format.new_palette();
    let own = !format.fixed && format.pool.is_empty() && format.transparent.is_none() && format.palette == starting_colours(format.palette.len()) && (format.kind.uses_palette() || format.kind == super::format::Kind::TrueColour);
    if own {
        let base = if palette.half_bright { palette.len() / 2 } else { palette.len() };
        for (i, c) in default_palette(base).into_iter().enumerate() {
            palette.set(i as u8, c);
        }
    }
    palette
}

/// A new picture of a format, with the palette of `palette_for`.
pub fn new_page(format: Format) -> Page {
    let palette = palette_for(&format);
    let mut page = Page::new(format);
    page.palette = palette;
    page
}

/// Where the nth character of a string starts, in bytes.
fn byte_of(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(b, _)| b)
}

/// Which way the caret moves in text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMove {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

/// The direction from one point to another, in degrees clockwise on the screen from straight right.
fn bearing(from: Pt, to: Pt) -> f32 {
    f64::from(to.1 - from.1).atan2(f64::from(to.0 - from.0)).to_degrees() as f32
}

/// An angle in degrees brought to between -180 and 180.
fn normal_angle(a: f32) -> f32 {
    let r = a.rem_euclid(360.0);
    if r > 180.0 { r - 360.0 } else { r }
}

impl Editor {
    pub fn new(page: Page) -> Editor {
        // The first colour is the page's own, so painting starts in the lightest.
        let fg = if page.palette.len() > 1 { 1 } else { 0 };
        Editor {
            fg,
            bg: 0,
            fg_rgb: None,
            bg_rgb: None,
            recent_rgb: Vec::new(),
            tool: Tool::Dotted,
            before_pick: Tool::Dotted,
            before_cells: Tool::Dotted,
            cell_slot: 1,
            brush_index: 0,
            brush_size: BUILT_IN[0].1,
            plane_fg: 1,
            plane_bg: 0,
            sizing: false,
            fill_seen: false,
            dither: super::dither::Dither::default(),
            gesture: Gesture::Idle,
            snap: 3,
            be_square: true,
            view: View::default(),
            revision: 0,
            saved: 0,
            refresh: None,
            refresh_everything: true,
            undone_by_u: false,
            stroke_open: false,
            pointer: (0, 0),
            origin: None,
            aids: Aids::new(page.width as i32, page.height as i32),
            custom: None,
            original: None,
            spare: None,
            mode: PaintMode::Color,
            auto_transp: false,
            spacing: Spacing::Continuous,
            nozzle: 10,
            flow: 8,
            bend: 4,
            rng: 0x2545_F491_4F6C_DD1D,
            selection: None,
            wand_contiguous: true,
            select_aids: SelectAids::default(),
            float: None,
            placed: None,
            placing: None,
            clip: None,
            cell_edit: CellEdit::default(),
            page,
        }
    }

    // ---------- Saving and refreshing ----------

    pub fn modified(&self) -> bool {
        self.revision != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.revision;
    }

    fn touch(&mut self) {
        self.revision += 1;
        self.undone_by_u = false;
    }

    /// The part of the page to draw again, if any (taken).
    pub fn take_refresh(&mut self) -> Option<Rect> {
        if std::mem::take(&mut self.refresh_everything) {
            self.refresh = None;
            return Some(self.page.rect());
        }
        self.refresh.take()
    }

    fn refresh_rect(&mut self, r: Rect) {
        if !r.is_empty() {
            self.refresh = Some(self.refresh.map_or(r, |old| old.union(r)));
        }
    }

    pub fn refresh_all(&mut self) {
        self.refresh_everything = true;
    }

    // ---------- Colours, brush and tools ----------

    /// Whether colours outside the palette can be painted: a HAM picture edited in colour, which shows whatever HAM
    /// makes of them, or a true colour picture.
    pub fn free_colours(&self) -> bool {
        self.page.plane.is_none() && !self.page.ham_values_mode() && (self.page.is_ham() || self.page.format.kind == super::format::Kind::TrueColour)
    }

    /// Chooses a colour outside the palette for a button, and keeps it among the recent ones.
    pub fn set_rgb(&mut self, button: Button, c: Rgb) {
        if button == Button::Left {
            self.fg_rgb = Some(c);
        } else {
            self.bg_rgb = Some(c);
        }
        self.recent_rgb.retain(|r| *r != c);
        self.recent_rgb.insert(0, c);
        self.recent_rgb.truncate(16);
    }

    pub fn ink(&self, button: Button) -> Ink {
        if let Some(ink) = self.mask_button_ink(button) {
            return ink;
        }
        if self.page.plane.is_some() {
            return Ink::Index(if button == Button::Left { self.plane_fg } else { self.plane_bg });
        }
        // With the cells' colours hidden the left button sets bits and the right clears them.
        if (self.page.colours_hidden || self.page.keep_cell_colours) && self.page.format.cells.is_some() && self.page.is_indexed() {
            return Ink::Index(u8::from(button == Button::Left));
        }
        if self.free_colours()
            && let Some(c) = if button == Button::Left { self.fg_rgb } else { self.bg_rgb }
        {
            return Ink::Rgb(c);
        }
        Ink::Index(if button == Button::Left { self.fg } else { self.bg })
    }

    pub fn set_colour(&mut self, button: Button, index: u8) {
        let count = if self.page.ham_values_mode() { self.page.ham_value_count().unwrap_or(0) } else { self.page.palette.len() };
        if usize::from(index) < count {
            // Choosing a colour is going back to the palette.
            self.page.plane = None;
            if button == Button::Left {
                self.fg = index;
                self.fg_rgb = None;
            } else {
                self.bg = index;
                self.bg_rgb = None;
            }
        }
    }

    /// Shows a palette colour changed while it's being chosen, without keeping a step: every pixel of that colour
    /// changes with it. False when the machine fixes that colour.
    pub fn preview_palette_colour(&mut self, before: &super::palette::Palette, index: u8, c: Rgb) -> bool {
        let mut p = before.clone();
        if !p.set(index, c) {
            return false;
        }
        if p != self.page.palette {
            self.page.palette = p;
            self.refresh_all();
        }
        true
    }

    /// A palette made by several colours changed at once, kept as one step of the history with this name.
    pub fn set_palette_step(&mut self, name: &str, palette: super::palette::Palette) -> bool {
        let kept = self.page.edit_palette(name, |p| *p = palette);
        if kept {
            self.touch();
        }
        self.refresh_all();
        kept
    }

    /// A palette of the library put into the picture, as one step (see `palette_tools::use_palette`). Gives how many
    /// colours were set.
    pub fn use_library_palette(&mut self, colours: &[Rgb], places: &[u8], remap: bool) -> usize {
        self.commit_text();
        let n = super::palette_tools::use_palette(&mut self.page, colours, places, remap);
        if n > 0 {
            self.touch();
            let last = self.page.palette.len().saturating_sub(1) as u8;
            self.fg = self.fg.min(last);
            self.bg = self.bg.min(last);
            self.layers_changed();
        }
        self.refresh_all();
        n
    }

    /// A palette file's colours fitted to the machine (see `palette_match`), put into the picture as one step.
    pub fn use_palette_plan(&mut self, plan: &super::palette_match::Plan, remap: bool) -> bool {
        self.commit_text();
        self.cancel();
        let done = super::palette_match::apply(&mut self.page, plan, remap);
        if done {
            self.touch();
            let last = self.page.palette.len().saturating_sub(1) as u8;
            if self.page.is_indexed() {
                self.fg = self.fg.min(last);
                self.bg = self.bg.min(last);
            }
            self.layers_changed();
        }
        self.refresh_all();
        done
    }

    /// Puts the palette back as it was before a colour was being chosen.
    pub fn restore_palette(&mut self, before: &super::palette::Palette) {
        if self.page.palette != *before {
            self.page.palette = before.clone();
            self.refresh_all();
        }
    }

    /// Keeps the palette as it is now as one step of the history, `before` being how it was.
    pub fn keep_palette(&mut self, before: &super::palette::Palette) {
        let after = std::mem::replace(&mut self.page.palette, before.clone());
        if self.page.edit_palette(tr("Change colour"), |p| *p = after) {
            self.touch();
        }
        self.refresh_all();
    }

    // ---------- Bitplanes ----------

    /// Draws on one bitplane of the current layer, as monochrome: the buttons paint 1 (set) or 0 (clear), and the
    /// other bits of the pixels stay as they are. False when the picture has no such plane.
    pub fn edit_plane(&mut self, plane: u8) -> bool {
        if plane >= self.page.plane_count() {
            return false;
        }
        self.commit_text();
        self.page.plane = Some(plane);
        true
    }

    /// Back to painting with the palette's colours.
    pub fn leave_plane(&mut self) {
        self.commit_text();
        self.page.plane = None;
    }

    /// Sets what a button paints on a bitplane: 1 (set) or 0 (clear).
    pub fn set_plane_ink(&mut self, button: Button, set: bool) {
        if button == Button::Left {
            self.plane_fg = u8::from(set);
        } else {
            self.plane_bg = u8::from(set);
        }
    }

    /// Shows or hides one bitplane, for looking only (a hidden plane shows as if its bit were 0).
    pub fn show_plane(&mut self, plane: u8, shown: bool) {
        if plane < self.page.plane_count() {
            let bit = 1u8 << plane;
            let view = &mut self.page.plane_view;
            view.hidden = if shown { view.hidden & !bit } else { view.hidden | bit };
            self.refresh_all();
        }
    }

    /// Shows one plane alone, in black and white, or (with none) the colours again.
    pub fn show_plane_alone(&mut self, plane: Option<u8>) {
        self.page.plane_view.alone = plane.filter(|&p| p < self.page.plane_count());
        self.refresh_all();
    }

    /// Shows the colours again: every plane on, none alone.
    pub fn show_colours(&mut self) {
        self.page.plane_view = Default::default();
        self.refresh_all();
    }

    /// The plane the Clear, Invert and Copy commands work on: the one being drawn on, or else the first.
    pub fn working_plane(&self) -> u8 {
        self.page.plane.unwrap_or(0)
    }

    fn plane_changed(&mut self, done: bool) -> bool {
        if done {
            self.refresh_all();
            self.touch();
        }
        done
    }

    pub fn clear_plane(&mut self, plane: u8) -> bool {
        self.cancel();
        let done = self.page.clear_plane(plane);
        self.plane_changed(done)
    }

    pub fn invert_plane(&mut self, plane: u8) -> bool {
        self.cancel();
        let done = self.page.invert_plane(plane);
        self.plane_changed(done)
    }

    pub fn copy_plane(&mut self, from: u8, to: u8) -> bool {
        self.cancel();
        let done = self.page.copy_plane(from, to);
        self.plane_changed(done)
    }

    /// Swaps two bitplanes; see `Page::swap_planes`.
    pub fn swap_planes(&mut self, a: u8, b: u8) -> Option<bool> {
        self.cancel();
        let done = self.page.swap_planes(a, b);
        self.plane_changed(done.is_some());
        done
    }

    /// Steps the foreground or background colour through the palette, round the ends.
    pub fn step_colour(&mut self, button: Button, forward: bool) {
        let n = self.page.palette.len().max(1);
        let now = usize::from(if button == Button::Left { self.fg } else { self.bg });
        let next = if forward { (now + 1) % n } else { (now + n - 1) % n };
        self.set_colour(button, next as u8);
    }

    pub fn brush(&self) -> Brush {
        match &self.custom {
            Some(b) => b.mask_brush(self.mode),
            None => brush_of(BUILT_IN[self.brush_index].0, self.brush_size),
        }
    }

    pub fn select_brush(&mut self, index: usize) {
        if index < BUILT_IN.len() {
            self.put_custom_away();
            self.brush_index = index;
            self.brush_size = BUILT_IN[index].1;
        }
    }

    pub fn resize_brush(&mut self, by: i32) {
        if self.custom.is_some() {
            for _ in 0..by.abs() {
                self.brush_op(if by < 0 { BrushOp::Smaller } else { BrushOp::Larger });
            }
            return;
        }
        self.brush_size = (self.brush_size + by).clamp(1, MOST_BRUSH);
    }

    pub fn select_tool(&mut self, tool: Tool) {
        self.cancel();
        self.cell_edit.select_cells = false;
        self.cell_edit.pasting = false;
        if self.page.ham_values_mode() && Self::blends(tool) {
            return;
        }
        if tool != Tool::Eyedropper {
            self.before_pick = tool;
        }
        self.tool = tool;
        self.sizing = false;
    }

    /// Tools that mix colours, which a HAM picture's values view (exact values only) can't use.
    pub fn blends(tool: Tool) -> bool {
        matches!(tool, Tool::Airbrush | Tool::Text)
    }

    /// Switches a HAM picture between editing colours and editing its HAM values (one undo step). The foreground and
    /// background are kept as values or colours that exist, and a tool that blends is put down.
    pub fn set_ham_values_mode(&mut self, on: bool) -> bool {
        self.cancel();
        if !self.page.set_ham_values_mode(on) {
            return false;
        }
        if on && Self::blends(self.tool) {
            self.tool = Tool::Dotted;
            self.before_pick = Tool::Dotted;
        }
        self.keep_colours_in_range();
        self.refresh_all();
        self.touch();
        true
    }

    /// Picture, Re-encode HAM: every value worked out again with these options (and base colours), one undo step.
    pub fn ham_reencode(&mut self, base: Option<Vec<Rgb>>, o: &super::ham_encode::Options) -> bool {
        self.cancel();
        let done = self.page.ham_reencode(base, o);
        if done {
            self.refresh_all();
            self.touch();
        }
        done
    }

    /// The foreground and background as colours (or values) the picture has.
    fn keep_colours_in_range(&mut self) {
        let count = if self.page.ham_values_mode() { self.page.ham_value_count().unwrap_or(1) } else { self.page.palette.len().max(1) };
        let last = (count - 1).min(255) as u8;
        self.fg = self.fg.min(last);
        self.bg = self.bg.min(last);
    }

    pub fn pick_colour_cursor(&mut self) {
        self.cancel();
        if self.tool != Tool::Eyedropper {
            self.before_pick = self.tool;
        }
        self.tool = Tool::Eyedropper;
    }

    // ---------- Gestures ----------

    /// The point as a tool takes it: a straight line kept to one direction with Shift.
    fn constrained(from: Pt, to: Pt, m: Mods) -> Pt {
        if m.shift { if (to.0 - from.0).abs() >= (to.1 - from.1).abs() { (to.0, from.1) } else { (from.0, to.1) } } else { to }
    }

    /// A polygon's side kept to 45 degrees with Shift.
    fn at_45(from: Pt, to: Pt, m: Mods) -> Pt {
        if !m.shift {
            return to;
        }
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (ax, ay) = (dx.abs(), dy.abs());
        if ax >= 2 * ay {
            (to.0, from.1)
        } else if ay >= 2 * ax {
            (from.0, to.1)
        } else {
            let d = ax.max(ay);
            (from.0 + d * dx.signum(), from.1 + d * dy.signum())
        }
    }

    /// The second corner of a rectangle, equal in width and height with Shift.
    fn squared(a: Pt, b: Pt, m: Mods) -> Pt {
        if !m.shift {
            return b;
        }
        let d = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        let sign = |v: i32| if v < 0 { -1 } else { 1 };
        (a.0 + d * sign(b.0 - a.0), a.1 + d * sign(b.1 - a.1))
    }

    /// The radii of an ellipse or circle pulled from `c` to `p`.
    fn radii(&self, tool: Tool, c: Pt, p: Pt, m: Mods) -> (i32, i32) {
        let (dx, dy) = ((p.0 - c.0).abs(), (p.1 - c.1).abs());
        match tool {
            Tool::Circle(_) => {
                let aspect = if self.be_square { self.page.aspect.max(0.1) } else { 1.0 };
                let r = (f64::from(dx) * f64::from(aspect)).hypot(f64::from(dy));
                (((r / f64::from(aspect)).round()) as i32, r.round() as i32)
            }
            _ if m.shift => (dx.max(dy), dx.max(dy)),
            _ => (dx, dy),
        }
    }

    /// What a shape tool drawn between these points paints, repeated by the symmetry when it is on.
    fn shape_paint(&self, tool: Tool, a: Pt, b: Pt, button: Button, m: Mods) -> Paint {
        let mut out = Vec::new();
        for image in self.images(a) {
            let a2 = image.at(a);
            // A circle or ellipse is carried by its centre; the rest by both their points.
            let b2 = if matches!(tool, Tool::Circle(_) | Tool::Ellipse(_)) { (a2.0 + b.0 - a.0, a2.1 + b.1 - a.1) } else { image.at(b) };
            out.extend(self.shape_paint_one(tool, a2, b2, button, m));
        }
        out
    }

    /// What a shape tool drawn between these points paints, once.
    fn shape_paint_one(&self, tool: Tool, a: Pt, b: Pt, button: Button, m: Mods) -> Paint {
        let ink = self.ink(button);
        let other = self.ink(if button == Button::Left { Button::Right } else { Button::Left });
        let of = |shape: raster::Shape, style: Style| -> Paint {
            match style {
                Style::Outline => self.dab(&shape.outline, button),
                Style::Filled => vec![(shape.fill, ink)],
                // Filled in the other colour and outlined in the one of the button.
                Style::Both => {
                    let mut paint = vec![(shape.fill, other)];
                    paint.extend(self.dab(&shape.outline, button));
                    paint
                }
            }
        };
        match tool {
            Tool::Line => self.dab(&raster::line(a, Self::constrained(a, b, m)), button),
            Tool::Curve => self.dab(&raster::line(a, b), button),
            Tool::Rectangle(s) => of(raster::rectangle(a, Self::squared(a, b, m)), s),
            Tool::Circle(s) => {
                let (rx, ry) = self.radii(tool, a, b, m);
                of(raster::ellipse(a, rx, ry, 0.0), s)
            }
            Tool::Ellipse(s) => {
                let (rx, ry) = self.radii(tool, a, b, m);
                of(raster::ellipse(a, rx, ry, 0.0), s)
            }
            _ => Vec::new(),
        }
    }

    fn polygon_paint(&self, corners: &[Pt], style: Style, button: Button, closed: bool) -> Paint {
        let Some(&first) = corners.first() else { return Vec::new() };
        let mut out = Vec::new();
        for image in self.images(first) {
            let moved: Vec<Pt> = corners.iter().map(|&c| image.at(c)).collect();
            out.extend(self.polygon_paint_one(&moved, style, button, closed));
        }
        out
    }

    fn polygon_paint_one(&self, corners: &[Pt], style: Style, button: Button, closed: bool) -> Paint {
        let ink = self.ink(button);
        let other = self.ink(if button == Button::Left { Button::Right } else { Button::Left });
        if !closed {
            return self.dab(&raster::polyline(corners, false), button);
        }
        let shape = raster::polygon(corners);
        match style {
            Style::Outline => self.dab(&shape.outline, button),
            Style::Filled => vec![(shape.fill, ink)],
            Style::Both => {
                let mut paint = vec![(shape.fill, other)];
                paint.extend(self.dab(&shape.outline, button));
                paint
            }
        }
    }

    /// What the gesture so far would paint, to show on the page before it is made.
    pub fn preview(&self) -> Paint {
        let paint = self.preview_plain();
        match self.dither.for_paint() {
            Some(pattern) if !paint.is_empty() => self.dithered(&paint, &pattern),
            _ => paint,
        }
    }

    fn preview_plain(&self) -> Paint {
        // Text being typed shows as the pixels it will become.
        if let Some(t) = &self.aids.text {
            return t.paint.clone();
        }
        if let Some(p) = self.brushing_preview() {
            return p;
        }
        match &self.gesture {
            Gesture::Idle | Gesture::Sizing { .. } | Gesture::Cells { .. } => Vec::new(),
            Gesture::Freehand { button, path, .. } => match self.tool {
                Tool::FilledFreehand(style) => {
                    let mut p = self.polygon_paint(path, style, *button, path.len() >= 3);
                    if path.len() < 3 {
                        p = self.polygon_paint(path, style, *button, false);
                    }
                    p
                }
                _ => Vec::new(),
            },
            Gesture::Drag { button, start, cur, traces, mods } => {
                if *traces {
                    Vec::new()
                } else {
                    self.shape_paint(self.tool, *start, *cur, *button, *mods)
                }
            }
            Gesture::Bend { button, a, b, bend } => self.curve_points(*a, *bend, *b, *button),
            Gesture::Turn { button, centre, rx, ry, angle, .. } => self.ellipse_paint(self.tool, *button, *centre, *rx, *ry, *angle),
            Gesture::Polygon { button, corners, cur } => {
                let mut c = corners.clone();
                c.push(*cur);
                let style = if let Tool::Polygon(s) = self.tool { s } else { Style::Outline };
                if style != Style::Outline && c.len() >= 3 {
                    // The shape as it would close, with its fill.
                    self.polygon_paint(&c, style, *button, true)
                } else {
                    self.polygon_paint(&c, style, *button, false)
                }
            }
        }
    }

    /// The brush along a curve through `bend` from `a` to `b` (an arc, as Deluxe Paint's curve is).
    fn curve_points(&self, a: Pt, bend: Pt, b: Pt, button: Button) -> Paint {
        self.images(a).iter().flat_map(|i| self.curve_points_one(i.at(a), i.at(bend), i.at(b), button)).collect()
    }

    fn curve_points_one(&self, a: Pt, bend: Pt, b: Pt, button: Button) -> Paint {
        // A quadratic curve passes through its control point only at the middle if the control is placed beyond it.
        let control = (2 * bend.0 - (a.0 + b.0) / 2, 2 * bend.1 - (a.1 + b.1) / 2);
        self.dab(&raster::curve(a, control, b), button)
    }

    fn begin(&mut self, name: &str) {
        if !self.stroke_open {
            self.page.begin_stroke(name);
            self.stroke_open = true;
        }
    }

    /// Paints lists of pixels into the open stroke, through the dither pattern when it is on.
    fn paint_into_stroke(&mut self, paint: &Paint) {
        match self.dither.for_paint() {
            Some(pattern) => {
                let mixed = self.dithered(paint, &pattern);
                self.paint_plain(&mixed);
            }
            None => self.paint_plain(paint),
        }
    }

    /// The paint with each pixel of the foreground or background colour taking the colour the pattern gives it at that
    /// place on the page: the foreground where the pattern's bit is set, the background where it isn't (so the two
    /// buttons make the same picture; with the gaps left, each button puts down only its own colour's pixels). Colours of
    /// a brush's own, and anything else, are kept as they are.
    pub fn dithered(&self, paint: &Paint, pattern: &super::dither::Pattern) -> Paint {
        let (fg, bg) = (self.ink(Button::Left), self.ink(Button::Right));
        let resolved = |ink: Ink| self.page.resolve(ink).unwrap_or(ink);
        let (rfg, rbg) = (resolved(fg), resolved(bg));
        let mut out: Paint = Vec::new();
        for (points, ink) in paint {
            let other = if *ink == fg || *ink == rfg {
                bg
            } else if *ink == bg || *ink == rbg {
                fg
            } else {
                out.push((points.clone(), *ink));
                continue;
            };
            if other == *ink || resolved(other) == resolved(*ink) {
                out.push((points.clone(), *ink));
                continue;
            }
            let is_fg = *ink == fg || *ink == rfg;
            let (mut here, mut there) = (Vec::new(), Vec::new());
            for &(x, y) in points {
                let set = self.dither.takes_foreground(pattern, x, y) == is_fg;
                if set { here.push((x, y)) } else { there.push((x, y)) }
            }
            if !here.is_empty() {
                out.push((here, *ink));
            }
            if !there.is_empty() && !self.dither.leave_gaps {
                out.push((there, other));
            }
        }
        out
    }

    /// Paints lists of pixels into the open stroke, drawing again what they touch.
    fn paint_plain(&mut self, paint: &Paint) {
        for (points, ink) in paint {
            let confined;
            let points = if self.selection.is_some() {
                confined = self.confined(points);
                &confined
            } else {
                points
            };
            // On a HAM picture the pixels are shown in their own colours over it while the pen moves; the values are
            // worked out once, when the stroke ends.
            self.page.plot_all(points, *ink);
            if let Some(&(fx, fy)) = points.first() {
                let (x0, y0, x1, y1) = points.iter().fold((fx, fy, fx, fy), |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)));
                self.refresh_rect(Rect::new(x0, y0, x1 + 1, y1 + 1));
            }
        }
    }

    /// The cell under a point takes the colour of the button: the foreground as its INK for the left, the background as
    /// its PAPER for the right.
    fn paint_cells_at(&mut self, p: Pt, button: Button) {
        let Some(rule) = self.page.format.cells else { return };
        if p.0 < 0 || p.1 < 0 || p.0 >= self.page.width as i32 || p.1 >= self.page.height as i32 {
            return;
        }
        let (cx, cy) = (p.0 / rule.width as i32, p.1 / rule.height as i32);
        let changed = if rule.background {
            // A multicolour cell: the slot chosen (1, 2, 3) takes the foreground colour, or the background with the right.
            let colour = if button == Button::Left { self.fg } else { self.bg };
            self.page.paint_cell_slot(cx, cy, Some(colour), None, Some(self.cell_slot))
        } else if button == Button::Left {
            self.page.paint_cell(cx, cy, Some(self.fg), None)
        } else {
            self.page.paint_cell(cx, cy, None, Some(self.bg))
        };
        self.flash_cell(cx, cy);
        if changed {
            let (x0, y0) = (cx * rule.width as i32, cy * rule.height as i32);
            self.refresh_rect(Rect::new(x0, y0, x0 + rule.width as i32, y0 + rule.height as i32));
        }
    }

    /// Shows or hides the cells' edges on the page.
    pub fn toggle_cell_grid(&mut self) {
        if self.page.format.cells.is_some() {
            self.view.cell_grid = !self.view.cell_grid;
        }
    }

    /// Shows each cell as its two colours only, or the picture again (the Layers panel's Bitmap row).
    pub fn toggle_attributes_only(&mut self) {
        let shown = self.bitmap_shown();
        self.show_bitmap(!shown);
    }

    /// Chooses what happens when a stroke asks a cell for more colours than it may have.
    pub fn set_clash(&mut self, clash: crate::paint::format::Clash) {
        self.page.format.clash = clash;
    }

    fn finish_stroke(&mut self) {
        if self.stroke_open {
            self.stroke_open = false;
            if let Some(dirty) = self.page.end_stroke() {
                self.refresh_rect(dirty);
                self.touch();
            }
        }
    }

    pub fn press(&mut self, p: Pt, button: Button, m: Mods) {
        let p = self.snapped(p);
        self.pointer = p;
        self.origin = Some(p);
        if self.cell_paste_press(p) {
            return;
        }
        if self.lasso_press(p) {
            return;
        }
        if self.press_aid(p) {
            return;
        }
        if (self.float.is_some() || self.placing.is_some()) && self.float_press(p, m) {
            return;
        }
        // The clicks that go on a gesture already begun.
        match &mut self.gesture {
            Gesture::Bend { bend, .. } => {
                *bend = p;
                return;
            }
            Gesture::Polygon { corners, cur, .. } => {
                let at = Self::at_45(*corners.last().unwrap_or(&p), p, m);
                let (first, len) = (corners[0], corners.len());
                let near_first = len >= 3 && (at.0 - first.0).abs() <= self.snap && (at.1 - first.1).abs() <= self.snap;
                let again = corners.last() == Some(&at);
                *cur = at;
                if near_first {
                    self.finish_polygon();
                } else if again && len >= 2 {
                    // A double-click ends the polygon where it is.
                    self.finish_polygon();
                } else if !again {
                    corners.push(at);
                }
                return;
            }
            Gesture::Idle => {}
            _ => return,
        }
        if self.sizing {
            self.gesture = Gesture::Sizing { start: p, cur: p };
            return;
        }
        match self.tool {
            Tool::PickBrush(_) | Tool::Select(_) | Tool::Airbrush => self.press_brush_tool(p, button, m),
            Tool::Dotted | Tool::Continuous => {
                self.begin(self.tool.step_name());
                let paint: Paint = self.images(p).iter().flat_map(|i| self.stamps(&[i.at(p)], button)).collect();
                self.paint_into_stroke(&paint);
                self.gesture = Gesture::Freehand { button, first: p, last: p, path: vec![p], axis: None };
            }
            Tool::FilledFreehand(_) => self.gesture = Gesture::Freehand { button, first: p, last: p, path: vec![p], axis: None },
            Tool::Line | Tool::Rectangle(_) | Tool::Circle(_) | Tool::Ellipse(_) | Tool::Curve => {
                if m.ctrl && self.tool != Tool::Curve {
                    self.begin(self.tool.step_name());
                }
                self.gesture = Gesture::Drag { button, start: p, cur: p, traces: m.ctrl && self.tool != Tool::Curve, mods: m };
            }
            Tool::Polygon(_) => self.gesture = Gesture::Polygon { button, corners: vec![p], cur: p },
            Tool::Fill => {
                let by = if m.alt {
                    FillBy::Border(if self.page.plane.is_some() { self.plane_bg } else { self.bg })
                } else if self.fill_seen {
                    FillBy::Seen
                } else {
                    FillBy::Layer
                };
                if p.0 >= 0 && p.1 >= 0 && p.0 < self.page.width as i32 && p.1 < self.page.height as i32 {
                    let ink = self.ink(button);
                    let name = self.tool.step_name().to_string();
                    let region = self.page.fill_region(p.0, p.1, by);
                    let region = self.confined(&region);
                    self.page.begin_stroke(&name);
                    match self.dither.for_fill() {
                        Some(pattern) => {
                            for (points, ink) in self.dithered(&vec![(region, ink)], &pattern) {
                                self.page.plot_all(&points, ink);
                            }
                        }
                        None => {
                            self.page.plot_all(&region, ink);
                        }
                    }
                    if let Some(dirty) = self.page.end_stroke() {
                        self.refresh_rect(dirty);
                        self.touch();
                    }
                }
            }
            Tool::CellColours => {
                if self.page.format.cells.is_some() {
                    self.begin(self.tool.step_name());
                    self.paint_cells_at(p, button);
                    self.gesture = Gesture::Cells { button, last: p };
                }
            }
            Tool::Eyedropper => {
                self.pick(p, button, m.shift);
                let back = self.before_pick;
                self.tool = back;
            }
            Tool::Text => {
                // A press on the text being typed picks it up; anywhere else puts it down and starts new text there.
                if self.text_hit(p) {
                    if let Some(t) = &self.aids.text {
                        self.aids.text_drag = Some((p.0 - t.at.0, p.1 - t.at.1));
                    }
                } else {
                    self.start_text(p, button);
                }
            }
        }
    }

    /// Takes the colour under the point as the foreground (left) or background (right): from the current layer, or
    /// with `seen` from what is seen.
    pub fn pick(&mut self, p: Pt, button: Button, seen: bool) {
        let ink = if seen {
            let flat = flatten::flatten(&self.page);
            if p.0 < 0 || p.1 < 0 || p.0 >= flat.width as i32 || p.1 >= flat.height as i32 {
                None
            } else {
                let i = p.1 as usize * flat.width + p.0 as usize;
                if flat.alpha[i] == 0 {
                    None
                } else if flat.index.is_empty() {
                    Some(Ink::Rgb(flat.rgb[i]))
                } else {
                    Some(Ink::Index(flat.index[i]))
                }
            }
        } else {
            self.page.layers[self.page.current].ink_at(p.0, p.1)
        };
        // Where any colour can be painted, the eyedropper takes the very colour.
        if let Some(Ink::Rgb(c)) = ink
            && self.free_colours()
        {
            self.set_rgb(button, c);
            return;
        }
        let index = match ink {
            Some(Ink::Index(i)) => Some(i),
            Some(Ink::Rgb(c)) => Some(self.page.palette.nearest(c)),
            None => None,
        };
        if let (Some(i), Some(p)) = (index, self.page.plane) {
            // On a bitplane the eyedropper takes that plane's bit.
            self.set_plane_ink(button, (i >> p) & 1 == 1);
        } else if let Some(i) = index {
            self.set_colour(button, i);
        }
    }

    /// The pointer moved, with or without a button down.
    pub fn drag(&mut self, p: Pt, m: Mods) {
        let p = self.snapped(p);
        self.pointer = p;
        if self.drag_aid(p, m) {
            return;
        }
        if self.brush_drag(p, m) {
            return;
        }
        match self.gesture.clone() {
            Gesture::Cells { button, last } => {
                for q in raster::line(last, p) {
                    self.paint_cells_at(q, button);
                }
                self.gesture = Gesture::Cells { button, last: p };
            }
            Gesture::Freehand { button, first, last, mut path, mut axis } => {
                let mut at = p;
                if m.shift {
                    if axis.is_none() && p != first {
                        axis = Some((p.0 - first.0).abs() >= (p.1 - first.1).abs());
                    }
                    if let Some(horizontal) = axis {
                        at = if horizontal { (p.0, first.1) } else { (first.0, p.1) };
                    }
                } else {
                    axis = None;
                }
                if at == last {
                    return;
                }
                match self.tool {
                    Tool::Dotted => {
                        let paint: Paint = self.images(first).iter().flat_map(|i| self.stamps(&[i.at(at)], button)).collect();
                        self.paint_into_stroke(&paint);
                    }
                    Tool::Continuous => {
                        let paint: Paint = self.images(first).iter().flat_map(|i| self.stamps(&raster::line(i.at(last), i.at(at)), button)).collect();
                        self.paint_into_stroke(&paint);
                    }
                    _ => {}
                }
                path.push(at);
                self.gesture = Gesture::Freehand { button, first, last: at, path, axis };
            }
            Gesture::Drag { button, start, traces, .. } => {
                self.gesture = Gesture::Drag { button, start, cur: p, traces: traces || m.ctrl && self.tool != Tool::Curve, mods: m };
                if m.ctrl && self.tool != Tool::Curve {
                    // Traces: the shape is left behind at every step.
                    self.begin(self.tool.step_name());
                    let paint = self.shape_paint(self.tool, start, p, button, m);
                    self.paint_into_stroke(&paint);
                    if let Gesture::Drag { traces, .. } = &mut self.gesture {
                        *traces = true;
                    }
                }
            }
            Gesture::Bend { button, a, b, .. } => self.gesture = Gesture::Bend { button, a, b, bend: p },
            Gesture::Polygon { button, corners, .. } => {
                let at = Self::at_45(*corners.last().unwrap_or(&p), p, m);
                self.gesture = Gesture::Polygon { button, corners, cur: at };
            }
            Gesture::Sizing { start, .. } => self.gesture = Gesture::Sizing { start, cur: p },
            Gesture::Turn { .. } | Gesture::Idle => {}
        }
    }

    pub fn release(&mut self, p: Pt, m: Mods) {
        let p = self.snapped(p);
        self.pointer = p;
        self.origin = None;
        if self.release_aid() {
            return;
        }
        if self.brush_release(p, m) {
            return;
        }
        match self.gesture.clone() {
            Gesture::Cells { .. } => {
                self.gesture = Gesture::Idle;
                self.finish_stroke();
            }
            Gesture::Freehand { button, path, .. } => {
                self.gesture = Gesture::Idle;
                match self.tool {
                    Tool::FilledFreehand(style) => {
                        let paint = self.polygon_paint(&path, style, button, path.len() >= 3);
                        self.stroke_open = false;
                        self.begin(self.tool.step_name());
                        self.paint_into_stroke(&paint);
                        self.finish_stroke();
                    }
                    _ => self.finish_stroke(),
                }
            }
            Gesture::Drag { button, start, traces, .. } => {
                if self.tool == Tool::Curve {
                    if p == start {
                        self.gesture = Gesture::Idle;
                    } else {
                        // The line is placed; the bend comes next.
                        let b = Self::constrained(start, p, m);
                        self.gesture = Gesture::Bend { button, a: start, b, bend: p };
                    }
                    return;
                }
                self.gesture = Gesture::Idle;
                let ellipse = matches!(self.tool, Tool::Ellipse(_)) && p != start && !traces;
                if ellipse && self.aids.turn_live {
                    // Deluxe Paint's way: the size is set; the mouse now turns it and a click sets it.
                    let (rx, ry) = self.radii(self.tool, start, p, m);
                    self.gesture = Gesture::Turn { button, centre: start, rx, ry, angle: 0.0, from: bearing(start, p), by_drag: false };
                    return;
                }
                let paint = self.shape_paint(self.tool, start, p, button, m);
                if traces || self.stroke_open {
                    self.paint_into_stroke(&paint);
                    self.finish_stroke();
                } else {
                    self.begin(self.tool.step_name());
                    self.paint_into_stroke(&paint);
                    self.finish_stroke();
                }
                if ellipse {
                    let (rx, ry) = self.radii(self.tool, start, p, m);
                    self.remember_ellipse(button, start, rx, ry, 0.0);
                }
            }
            Gesture::Bend { button, a, b, bend } => {
                self.gesture = Gesture::Idle;
                let paint: Paint = self.curve_points(a, bend, b, button);
                self.begin(self.tool.step_name());
                self.paint_into_stroke(&paint);
                self.finish_stroke();
            }
            Gesture::Sizing { start, cur } => {
                self.gesture = Gesture::Idle;
                self.sizing = false;
                let size = (cur.0 - start.0).abs().max((cur.1 - start.1).abs()) + 1;
                self.brush_size = size.clamp(1, MOST_BRUSH);
            }
            Gesture::Polygon { .. } | Gesture::Turn { .. } | Gesture::Idle => {}
        }
    }

    /// Closes the polygon and paints it.
    pub fn finish_polygon(&mut self) {
        if let Tool::PickBrush(true) = self.tool {
            return self.finish_pick_polygon();
        }
        if let Gesture::Polygon { button, corners, .. } = std::mem::replace(&mut self.gesture, Gesture::Idle) {
            let style = if let Tool::Polygon(s) = self.tool { s } else { Style::Outline };
            if corners.len() >= 2 {
                let paint = self.polygon_paint(&corners, style, button, true);
                self.begin(self.tool.step_name());
                self.paint_into_stroke(&paint);
                self.finish_stroke();
            }
        }
    }

    /// Backspace in a polygon takes the last corner away; with none left, the polygon is given up.
    pub fn remove_corner(&mut self) {
        if let Gesture::Polygon { corners, cur, .. } = &mut self.gesture {
            corners.pop();
            if let Some(last) = corners.last() {
                *cur = *last;
            } else {
                self.gesture = Gesture::Idle;
            }
        }
    }

    /// Space or Esc: whatever is under way is given up (Space closes a polygon, as Deluxe Paint's does).
    pub fn cancel(&mut self) {
        // Text being typed is put down; an ellipse turned by its handle goes back as it was.
        self.commit_text();
        if let Gesture::Turn { by_drag: true, .. } = self.gesture
            && let Some(r) = self.page.redo()
        {
            self.refresh_rect(r);
            self.revision += 1;
        }
        self.aids.adjust = Adjust::Off;
        self.aids.placing = false;
        if self.stroke_open {
            self.page.cancel_stroke();
            self.stroke_open = false;
            self.refresh_all();
        }
        self.gesture = Gesture::Idle;
        self.sizing = false;
        self.origin = None;
        self.float = None;
        self.placed = None;
        self.placing = None;
    }

    /// Space: closes a polygon in progress, else gives up what is under way. Gives whether anything was.
    pub fn space(&mut self) -> bool {
        match self.gesture {
            Gesture::Polygon { .. } => {
                self.finish_polygon();
                true
            }
            Gesture::Idle => false,
            _ => {
                self.cancel();
                true
            }
        }
    }

    pub fn enter(&mut self) -> bool {
        if self.float.is_some() {
            return self.place_transform();
        }
        if matches!(self.gesture, Gesture::Polygon { .. }) {
            self.finish_polygon();
            true
        } else {
            false
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.gesture, Gesture::Idle) || self.float.is_some() || self.placing.is_some()
    }

    // ---------- The grid, symmetry, text and turning ----------

    /// A point as a tool takes it: moved to the grid, when the grid is on and the tool is one it applies to.
    fn snapped(&self, p: Pt) -> Pt {
        if matches!(self.tool, Tool::Fill | Tool::Eyedropper) || self.aids.adjust != Adjust::Off || matches!(self.gesture, Gesture::Turn { .. }) { p } else { self.aids.grid.snap(p) }
    }

    /// The ways the symmetry carries a point to its copies (just the point itself with it off).
    fn images(&self, anchor: Pt) -> Vec<Image> {
        self.aids.symmetry.images(anchor, (self.page.width as i32, self.page.height as i32))
    }

    pub fn toggle_grid(&mut self) {
        self.aids.grid.on = !self.aids.grid.on;
        // Snapping to a grid you can't see is confusing, so turning it on shows the grid too.
        if self.aids.grid.on {
            self.aids.grid.show = true;
        }
    }

    /// Shows or hides the grid's lines, leaving snapping as it is.
    pub fn toggle_grid_shown(&mut self) {
        self.aids.grid.show = !self.aids.grid.show;
    }

    pub fn toggle_symmetry(&mut self) {
        self.aids.symmetry.on = !self.aids.symmetry.on;
    }

    /// Grid, Adjust: the next drag on the page sizes a cell and puts the grid where it starts.
    pub fn adjust_grid(&mut self) {
        self.aids.adjust = Adjust::Waiting;
    }

    /// Symmetry, Place: the next press on the page is the centre.
    pub fn place_centre(&mut self) {
        self.aids.placing = true;
    }

    /// The presses that belong to an aid rather than to the tool: setting a turned ellipse, sizing the grid, placing
    /// the centre, taking hold of an ellipse's handle. Gives whether it took the press.
    fn press_aid(&mut self, p: Pt) -> bool {
        if let Gesture::Turn { by_drag: false, .. } = self.gesture {
            self.finish_turn();
            return true;
        }
        if self.aids.adjust != Adjust::Off {
            self.aids.adjust = Adjust::Dragging(p, p);
            return true;
        }
        if self.aids.placing {
            self.aids.symmetry.centre = p;
            self.aids.placing = false;
            return true;
        }
        matches!(self.gesture, Gesture::Idle) && self.grab_handle(p)
    }

    /// The pointer moves or lets go during one of those.
    fn drag_aid(&mut self, p: Pt, m: Mods) -> bool {
        if let Some((gx, gy)) = self.aids.text_drag {
            if let Some(t) = &mut self.aids.text {
                t.at = (p.0 - gx, p.1 - gy);
            }
            self.relayout_text();
            return true;
        }
        if let Adjust::Dragging(from, _) = self.aids.adjust {
            self.aids.adjust = Adjust::Dragging(from, p);
            return true;
        }
        if let Gesture::Turn { button, centre, rx, ry, from, by_drag, .. } = self.gesture {
            let mut angle = normal_angle(bearing(centre, p) - from);
            if m.shift {
                angle = (angle / 15.0).round() * 15.0;
            }
            self.gesture = Gesture::Turn { button, centre, rx, ry, angle: angle.round(), from, by_drag };
            return true;
        }
        false
    }

    fn release_aid(&mut self) -> bool {
        if self.aids.text_drag.take().is_some() {
            return true;
        }
        if let Adjust::Dragging(from, to) = self.aids.adjust {
            self.aids.grid = self.aids.grid.sized_by_drag(from, to);
            self.aids.adjust = Adjust::Off;
            return true;
        }
        match self.gesture {
            Gesture::Turn { by_drag: true, .. } => {
                self.finish_turn();
                true
            }
            Gesture::Turn { .. } => true,
            _ => false,
        }
    }

    /// What an ellipse of this tool's style paints, turned by `angle` degrees about `centre`.
    fn ellipse_paint(&self, tool: Tool, button: Button, centre: Pt, rx: i32, ry: i32, angle: f32) -> Paint {
        let Tool::Ellipse(style) = tool else { return Vec::new() };
        let ink = self.ink(button);
        let other = self.ink(if button == Button::Left { Button::Right } else { Button::Left });
        let mut out = Vec::new();
        for image in self.images(centre) {
            let shape = raster::ellipse(image.at(centre), rx, ry, image.degrees(angle));
            match style {
                Style::Outline => out.extend(self.dab(&shape.outline, button)),
                Style::Filled => out.push((shape.fill, ink)),
                Style::Both => {
                    out.push((shape.fill, other));
                    out.extend(self.dab(&shape.outline, button));
                }
            }
        }
        out
    }

    /// Sets the ellipse being turned: it is painted at the angle it has.
    fn finish_turn(&mut self) {
        let Gesture::Turn { button, centre, rx, ry, angle, .. } = std::mem::replace(&mut self.gesture, Gesture::Idle) else { return };
        let paint = self.ellipse_paint(self.tool, button, centre, rx, ry, angle);
        self.stroke_open = false;
        self.begin(self.tool.step_name());
        self.paint_into_stroke(&paint);
        self.finish_stroke();
        self.remember_ellipse(button, centre, rx, ry, angle);
    }

    fn remember_ellipse(&mut self, button: Button, centre: Pt, rx: i32, ry: i32, angle: f32) {
        // A circle looks the same turned, so it gets no handle.
        self.aids.last_ellipse = (rx != ry).then_some(Turned { button, centre, rx, ry, angle, revision: self.revision });
    }

    /// Where the handle of the ellipse just drawn is, to turn it by: out beyond one end of it. None when something
    /// else has been done since.
    pub fn ellipse_handle(&self) -> Option<Pt> {
        let t = self.aids.last_ellipse?;
        if t.revision != self.revision || !matches!(self.tool, Tool::Ellipse(_)) || !matches!(self.gesture, Gesture::Idle) {
            return None;
        }
        let reach = f64::from(t.rx) + f64::from((3 * self.snap).max(3));
        let (sin, cos) = f64::from(t.angle).to_radians().sin_cos();
        Some((t.centre.0 + (reach * cos).round() as i32, t.centre.1 + (reach * sin).round() as i32))
    }

    /// A press on the handle takes the ellipse back, to be drawn again as the pointer turns it.
    fn grab_handle(&mut self, p: Pt) -> bool {
        let (Some(t), Some(h)) = (self.aids.last_ellipse, self.ellipse_handle()) else { return false };
        let near = 2 * self.snap + 2;
        if (p.0 - h.0).abs() > near || (p.1 - h.1).abs() > near || self.page.undo_names().last().copied() != Some(self.tool.step_name()) {
            return false;
        }
        let Some(r) = self.page.undo() else { return false };
        self.refresh_rect(r);
        self.revision += 1;
        self.gesture = Gesture::Turn { button: t.button, centre: t.centre, rx: t.rx, ry: t.ry, angle: t.angle, from: bearing(t.centre, p) - t.angle, by_drag: true };
        true
    }

    /// The angle an ellipse is being turned to, for the Title Bar.
    pub fn turning(&self) -> Option<f32> {
        if let Gesture::Turn { angle, .. } = self.gesture { Some(angle) } else { None }
    }

    // ---------- Text ----------

    pub fn text_editing(&self) -> bool {
        self.aids.text.is_some()
    }

    /// The pixels of some text in the font chosen. Crisp text is the colour or nothing; smoothed text blends the colour
    /// into what is under it, each edge pixel then going to the nearest colour the palette has.
    fn text_paint(&self, bitmap: &text::Bitmap, at: Pt, button: Button) -> Paint {
        let once = self.text_paint_once(bitmap, at, button);
        let images = self.images(at);
        if images.len() <= 1 {
            return once;
        }
        // Carried to the symmetry's copies, as the other tools' strokes are (mirrored copies read backwards, as
        // Deluxe Paint's did).
        images.iter().flat_map(|image| once.iter().map(move |(points, ink)| (points.iter().map(|&p| image.at(p)).collect::<Vec<Pt>>(), *ink))).collect()
    }

    fn text_paint_once(&self, bitmap: &text::Bitmap, at: Pt, button: Button) -> Paint {
        let ink = self.ink(button);
        let font = &self.aids.font;
        let mut solid = Vec::new();
        if !font.smooth || font.is_bitmap() || self.page.plane.is_some() {
            for y in 0..bitmap.height {
                for x in 0..bitmap.width {
                    if bitmap.at(x, y) >= 128 {
                        solid.push((at.0 + x, at.1 + y));
                    }
                }
            }
            let mut out = vec![(solid, ink)];
            if font.is_bitmap() && font.print && self.page.plane.is_none() {
                out.push((print_paper(bitmap, at), self.ink(if button == Button::Left { Button::Right } else { Button::Left })));
            }
            return out;
        }
        let flat = flatten::flatten(&self.page);
        let colour = |ink: Ink| match ink {
            Ink::Index(i) => self.page.palette.get(i),
            Ink::Rgb(c) => c,
        };
        let (fg, bg) = (colour(ink), self.page.palette.get(self.bg));
        let mut groups: std::collections::BTreeMap<[u8; 3], (Ink, Vec<Pt>)> = std::collections::BTreeMap::new();
        for y in 0..bitmap.height {
            for x in 0..bitmap.width {
                let cover = u32::from(bitmap.at(x, y));
                let (px, py) = (at.0 + x, at.1 + y);
                if cover == 0 || px < 0 || py < 0 || px >= self.page.width as i32 || py >= self.page.height as i32 {
                    continue;
                }
                let (this, key) = if cover >= 250 {
                    (ink, colour(ink))
                } else {
                    let i = py as usize * flat.width + px as usize;
                    let under = if flat.alpha[i] == 0 { bg } else { flat.rgb[i] };
                    let mix = |k: usize| ((u32::from(under[k]) * (255 - cover) + u32::from(fg[k]) * cover + 127) / 255) as u8;
                    let blended = [mix(0), mix(1), mix(2)];
                    if self.page.is_indexed() {
                        let n = self.page.palette.nearest(blended);
                        (Ink::Index(n), self.page.palette.get(n))
                    } else {
                        (Ink::Rgb(blended), blended)
                    }
                };
                groups.entry(key).or_insert_with(|| (this, Vec::new())).1.push((px, py));
            }
        }
        groups.into_values().map(|(ink, points)| (points, ink)).collect()
    }

    /// Works the text out again after it, or where it is, or the font, has changed.
    pub fn relayout_text(&mut self) {
        let Some(t) = &self.aids.text else { return };
        let (at, caret, button) = (self.text_place(t.at), t.caret, t.button);
        let width = (self.page.width as i32 - at.0).max(1);
        let rendered = text::render(&self.aids.font, &t.text, width, caret);
        let paint = self.text_paint(&rendered.bitmap, at, button);
        let caret_at = (at.0 + rendered.caret.0, at.1 + rendered.caret.1, rendered.caret.2);
        let mut bounds = Rect::new(caret_at.0, caret_at.1, caret_at.0 + 1, caret_at.1 + caret_at.2);
        for (points, _) in &paint {
            for &(x, y) in points {
                bounds = bounds.union(Rect::new(x, y, x + 1, y + 1));
            }
        }
        if let Some(t) = &mut self.aids.text {
            t.paint = paint;
            t.bounds = bounds;
            t.caret_at = caret_at;
        }
    }

    /// Starts text at a point, putting down any that was being typed.
    pub fn start_text(&mut self, p: Pt, button: Button) {
        self.commit_text();
        self.aids.text = Some(TextEdit { at: p, text: String::new(), caret: 0, button, paint: Vec::new(), bounds: Rect::new(p.0, p.1, p.0 + 1, p.1 + 1), caret_at: (p.0, p.1, 8) });
        self.relayout_text();
    }

    /// Whether a point is on the text being typed (so that a press there picks it up).
    fn text_hit(&self, p: Pt) -> bool {
        self.aids.text.as_ref().is_some_and(|t| p.0 >= t.bounds.x0 - 2 && p.0 <= t.bounds.x1 + 1 && p.1 >= t.bounds.y0 - 2 && p.1 <= t.bounds.y1 + 1)
    }

    /// The text goes onto the layer as pixels, one step in the history. Gives whether there was any.
    pub fn commit_text(&mut self) -> bool {
        let Some(t) = self.aids.text.take() else { return false };
        self.aids.text_drag = None;
        if t.text.trim().is_empty() {
            self.refresh_all();
            return false;
        }
        self.stroke_open = false;
        self.begin(Tool::Text.step_name());
        self.paint_into_stroke(&t.paint);
        self.finish_stroke();
        self.print_cells(&t);
        true
    }

    /// Types characters at the caret. A new line is kept; other control characters are not.
    pub fn type_str(&mut self, s: &str) {
        let Some(t) = &mut self.aids.text else { return };
        let clean: String = s.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| *c == '\n' || !c.is_control()).collect();
        if clean.is_empty() {
            return;
        }
        let at = byte_of(&t.text, t.caret);
        t.text.insert_str(at, &clean);
        t.caret += clean.chars().count();
        self.relayout_text();
    }

    pub fn type_char(&mut self, c: char) {
        self.type_str(c.encode_utf8(&mut [0; 4]));
    }

    pub fn text_backspace(&mut self) {
        let Some(t) = &mut self.aids.text else { return };
        if t.caret > 0 {
            let at = byte_of(&t.text, t.caret - 1);
            t.text.remove(at);
            t.caret -= 1;
            self.relayout_text();
        }
    }

    pub fn text_delete(&mut self) {
        let Some(t) = &mut self.aids.text else { return };
        if t.caret < t.text.chars().count() {
            let at = byte_of(&t.text, t.caret);
            t.text.remove(at);
            self.relayout_text();
        }
    }

    /// The caret moved: a character each way, a line up or down, or to the ends of its line.
    pub fn text_move(&mut self, to: TextMove) {
        let Some(t) = &mut self.aids.text else { return };
        let chars: Vec<char> = t.text.chars().collect();
        let line_start = |c: usize| chars[..c].iter().rposition(|&ch| ch == '\n').map_or(0, |i| i + 1);
        let line_end = |c: usize| chars[c..].iter().position(|&ch| ch == '\n').map_or(chars.len(), |i| c + i);
        t.caret = match to {
            TextMove::Left => t.caret.saturating_sub(1),
            TextMove::Right => (t.caret + 1).min(chars.len()),
            TextMove::Home => line_start(t.caret),
            TextMove::End => line_end(t.caret),
            TextMove::Up => {
                let start = line_start(t.caret);
                if start == 0 {
                    0
                } else {
                    let column = t.caret - start;
                    let before = line_start(start - 1);
                    before + column.min(start - 1 - before)
                }
            }
            TextMove::Down => {
                let end = line_end(t.caret);
                if end >= chars.len() {
                    chars.len()
                } else {
                    let column = t.caret - line_start(t.caret);
                    let next = end + 1;
                    next + column.min(line_end(next) - next)
                }
            }
        };
        self.relayout_text();
    }

    /// The font changed (in Choose Font): the text being typed is set again.
    pub fn set_font(&mut self, font: text::FontSpec) {
        self.aids.font = font;
        self.relayout_text();
    }

    // ---------- Actions ----------

    pub fn undo(&mut self) -> bool {
        self.cancel();
        let size = (self.page.width, self.page.height);
        match self.page.undo() {
            Some(r) => {
                self.size_changed_from(size);
                self.keep_colours_in_range();
                self.refresh_rect(r);
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        self.cancel();
        let size = (self.page.width, self.page.height);
        match self.page.redo() {
            Some(r) => {
                self.size_changed_from(size);
                self.keep_colours_in_range();
                self.refresh_rect(r);
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    /// `u`: undoes, and a second time puts it back, as Deluxe Paint's does.
    pub fn undo_toggle(&mut self) {
        let again = self.undone_by_u;
        let done = if again { self.redo() } else { self.undo() };
        self.undone_by_u = done && !again;
    }

    /// CLR: the layer is cleared to the background colour (the bottom one) or to nothing (the others).
    pub fn clear(&mut self) -> bool {
        self.cancel();
        let ink = if self.page.current == 0 { Some(Ink::Index(self.bg)) } else { None };
        let done = self.page.clear_layer(ink);
        if done {
            self.refresh_all();
            self.touch();
        }
        done
    }

    /// The steps by name, the picture as it was first included, and which one the picture is at.
    pub fn steps(&self) -> (Vec<String>, usize) {
        let mut names: Vec<String> = vec![tr("Original").to_string()];
        let done = self.page.undo_names();
        let at = done.len();
        names.extend(done.into_iter().map(step_name));
        names.extend(self.page.redo_names().into_iter().map(step_name));
        (names, at)
    }

    /// Goes back (or forward) to how the picture was after step `n` (0 is how it started).
    pub fn go_to_step(&mut self, n: usize) {
        self.cancel();
        let at = self.page.undo_names().len();
        let mut changed = false;
        if n < at {
            for _ in 0..at - n {
                if let Some(r) = self.page.undo() {
                    self.refresh_rect(r);
                    changed = true;
                }
            }
        } else {
            for _ in 0..n - at {
                if let Some(r) = self.page.redo() {
                    self.refresh_rect(r);
                    changed = true;
                }
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    // ---------- Layers ----------

    fn layers_changed(&mut self) {
        self.cancel();
        self.refresh_all();
        self.touch();
    }

    /// The page was changed from outside the editor's own tools (a tile map's Tiles panel): drawn again, and the
    /// picture marked as changed.
    pub fn page_changed(&mut self) {
        self.layers_changed();
    }

    /// Picture, Effects and Remove stray pixels: the colours a change worked out are painted into the layer, as one
    /// undo step with this name. False when nothing changed.
    pub fn apply_change(&mut self, name: &str, change: &super::effects::Change) -> bool {
        self.cancel();
        let done = super::effects::apply(&mut self.page, change, name).is_some();
        if done {
            self.refresh_all();
            self.touch();
        }
        done
    }

    pub fn new_layer(&mut self) {
        let n = self.page.layers.len() + 1;
        let name = crate::i18n::tf!("Layer {n}");
        self.page.add_layer(&name);
        self.layers_changed();
    }

    /// A converted picture put in as a layer, with a new palette if it has one (see `Page::import_layer`).
    pub fn import_layer(&mut self, layer: super::page::Layer, palette: Option<super::palette::Palette>, replace: bool) {
        self.page.import_layer(layer, palette, replace);
        self.layers_changed();
    }

    /// After a step that may have changed the page's size (crop, resize, canvas size): what was selected is gone and
    /// the page is fitted to the window again.
    fn size_changed_from(&mut self, size: (usize, usize)) {
        if size != (self.page.width, self.page.height) {
            self.selection = None;
            self.view.fit = true;
            self.refresh_all();
        }
    }

    /// The picture a new size (crop, resize or canvas size), as one step (see `Page::replace_whole`).
    pub fn replace_whole(&mut self, name: &str, snap: super::page::WholeSnap) {
        self.cancel();
        self.selection = None;
        self.page.replace_whole(name, snap);
        self.view.fit = true;
        self.layers_changed();
    }

    /// The picture with fewer colours, as one step (see `Page::reduce_to`).
    pub fn reduce_to(&mut self, palette: super::palette::Palette, surfaces: Vec<(usize, super::page::Surface)>) {
        self.remap_to("Reduce colours", palette, surfaces);
    }

    /// A new palette and new pixels for the layers, as one step with this name (Reduce colours, Shared palette).
    pub fn remap_to(&mut self, name: &str, palette: super::palette::Palette, surfaces: Vec<(usize, super::page::Surface)>) {
        self.page.reduce_to(name, palette, surfaces);
        // The colours in hand may be among those that went.
        let last = self.page.palette.len().saturating_sub(1) as u8;
        self.fg = self.fg.min(last);
        self.bg = self.bg.min(last);
        self.layers_changed();
    }

    /// More palette places, as one step; the pixels stay as they are.
    pub fn increase_to(&mut self, palette: super::palette::Palette) {
        self.page.reduce_to("Increase colours", palette, Vec::new());
        self.layers_changed();
    }

    pub fn duplicate_layer(&mut self) {
        self.page.duplicate_layer();
        self.layers_changed();
    }

    pub fn delete_layer(&mut self, at: usize) -> bool {
        let done = self.page.delete_layer(at);
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn merge_down(&mut self, at: usize) -> bool {
        let done = self.page.merge_down(at);
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn merge_visible(&mut self) -> bool {
        let done = self.page.merge_visible();
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn flatten_image(&mut self) -> bool {
        let done = self.page.flatten_image();
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn move_layer(&mut self, from: usize, to: usize) -> bool {
        let done = self.page.move_layer(from, to);
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn set_layer(&mut self, at: usize, props: Props) -> bool {
        let done = self.page.set_props(at, props);
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn select_layer(&mut self, at: usize) {
        self.cancel();
        self.page.select_layer(at);
    }

    pub fn hide_others(&mut self, keep: usize) {
        self.page.hide_others(keep);
        self.layers_changed();
    }

    pub fn show_all_layers(&mut self) {
        self.page.show_all();
        self.layers_changed();
    }

    // ---------- Keys ----------

    /// A character typed with the picture in front. Says what to ask of the screen, if anything; the pictures's own
    /// changes are made here.
    pub fn key_char(&mut self, c: char) -> Option<Ask> {
        if self.cell_key(c) {
            return None;
        }
        let outline = Style::Outline;
        let filled = Style::Filled;
        match c {
            's' => self.select_tool(Tool::Dotted),
            'd' => self.select_tool(Tool::Continuous),
            'D' => self.select_tool(Tool::FilledFreehand(filled)),
            'v' => self.select_tool(Tool::Line),
            'q' => self.select_tool(Tool::Curve),
            'f' => self.select_tool(Tool::Fill),
            'r' => self.select_tool(Tool::Rectangle(outline)),
            'R' => self.select_tool(Tool::Rectangle(filled)),
            'c' => self.select_tool(Tool::Circle(outline)),
            'C' => self.select_tool(Tool::Circle(filled)),
            'e' => self.select_tool(Tool::Ellipse(outline)),
            'E' => self.select_tool(Tool::Ellipse(filled)),
            't' => self.select_tool(Tool::Text),
            'g' | 'G' => self.toggle_grid(),
            '/' => self.toggle_symmetry(),
            ',' => self.pick_colour_cursor(),
            '.' => self.select_brush(0),
            '-' => self.resize_brush(-1),
            '=' | '+' => self.resize_brush(1),
            '_' => self.resize_brush(-2),
            'u' => self.undo_toggle(),
            'K' => {
                self.clear();
            }
            // Dither: on and off, and inverted. (D is the Continuous freehand tool's, as in Deluxe Paint.)
            'i' => self.dither.on = !self.dither.on,
            'I' => self.dither.invert = !self.dither.invert,
            '[' => self.step_colour(Button::Left, false),
            ']' => self.step_colour(Button::Left, true),
            '{' => self.step_colour(Button::Right, false),
            '}' => self.step_colour(Button::Right, true),
            'm' => return Some(Ask::Magnify),
            '>' => return Some(Ask::ZoomIn),
            '<' => return Some(Ask::ZoomOut),
            '|' => return Some(Ask::Coords),
            'S' => return Some(Ask::ShowPage),
            'n' => return Some(Ask::CentreHere),
            'F' => return Some(Ask::FillType),
            'T' => return Some(Ask::FontBox),
            // The keys of tools and requesters that come in later steps: kept, so they don't type into anything.
            'b' => self.select_tool(Tool::PickBrush(false)),
            'B' | 'Z' | 'h' | 'H' | 'X' | 'Y' | 'x' | 'y' | 'z' | 'o' | 'O' => {
                self.key_brush(c);
            }
            'p' | 'P' | 'V' | 'a' | 'j' | '`' | '~' => return Some(Ask::NotYet),
            _ => {}
        }
        None
    }

    /// Alt with a letter: the Amiga key of Deluxe Paint, which makes a shape filled and outlined.
    pub fn key_alt(&mut self, c: char) {
        let both = Style::Both;
        match c {
            'c' => self.select_tool(Tool::Circle(both)),
            'd' => self.select_tool(Tool::FilledFreehand(both)),
            'e' => self.select_tool(Tool::Ellipse(both)),
            'r' => self.select_tool(Tool::Rectangle(both)),
            _ => {
                self.key_alt_brush(c);
            }
        }
    }

    /// Home, the PC's Help key: freehand with the one-pixel brush.
    pub fn key_help(&mut self) {
        self.select_tool(Tool::Dotted);
        self.select_brush(0);
    }
}

/// A step's name as the page keeps it, in the language chosen.
pub fn step_name(name: &str) -> String {
    let known = [tr("New layer"), tr("Duplicate layer"), tr("Delete layer"), tr("Move layer"), tr("Layer properties"), tr("Merge down"), tr("Merge visible"), tr("Flatten image"), tr("Hide other layers"), tr("Show all layers"), tr("Clear"), tr("Exchange colours"), tr("Flash"), tr("Clear bitplane"), tr("Invert bitplane"), tr("Copy bitplane"), tr("Swap bitplanes")];
    let english = ["New layer", "Duplicate layer", "Delete layer", "Move layer", "Layer properties", "Merge down", "Merge visible", "Flatten image", "Hide other layers", "Show all layers", "Clear", "Exchange colours", "Flash", "Clear bitplane", "Invert bitplane", "Copy bitplane", "Swap bitplanes"];
    match english.iter().position(|e| *e == name) {
        Some(i) => known[i].to_string(),
        None => cells::step_name(name).or_else(|| cell_edit::step_name(name)).unwrap_or_else(|| selecting::step_name(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        let mut f = Format::custom(40, 30, 8);
        f.palette = starting_colours(8);
        Editor::new(Page::new(f))
    }

    fn seen(e: &Editor, x: i32, y: i32) -> Option<Ink> {
        e.page.layers[e.page.current].ink_at(x, y)
    }

    #[test]
    fn a_palette_colour_is_shown_as_chosen_and_kept_as_one_undoable_step() {
        let mut e = editor();
        let before = e.page.palette.clone();
        let _ = e.take_refresh();
        assert!(e.preview_palette_colour(&before, 2, [10, 200, 30]));
        assert_eq!(e.page.palette.get(2), [10, 200, 30]);
        assert!(e.take_refresh().is_some(), "the picture is drawn again with the new colour");
        assert!(!e.modified(), "a preview isn't a change yet");
        e.restore_palette(&before);
        assert_eq!(e.page.palette, before);
        assert!(e.preview_palette_colour(&before, 2, [10, 200, 30]));
        e.keep_palette(&before);
        assert!(e.modified());
        assert_eq!(e.page.palette.get(2), [10, 200, 30]);
        assert!(e.undo());
        assert_eq!(e.page.palette, before);
        let mut fixed = before.clone();
        fixed.locked[3] = true;
        assert!(!e.preview_palette_colour(&fixed, 3, [1, 2, 3]), "a colour the machine fixes can't be changed");
    }

    #[test]
    fn the_default_palette_has_32_colours_of_its_own() {
        let p = default_palette(32);
        assert_eq!(p.len(), 32);
        assert_ne!(p, starting_colours(32));
        assert_eq!(default_palette(8).len(), 8);
        assert_eq!(default_palette(64).len(), 64);
        let page = new_page(Format::custom(10, 10, 32));
        assert_eq!(page.palette.colours, p);
    }

    #[test]
    fn left_paints_the_foreground_and_right_the_background() {
        let mut e = editor();
        e.fg = 3;
        e.bg = 5;
        e.select_tool(Tool::Dotted);
        e.press((2, 2), Button::Left, Mods::default());
        e.release((2, 2), Mods::default());
        e.press((4, 4), Button::Right, Mods::default());
        e.release((4, 4), Mods::default());
        assert_eq!(seen(&e, 2, 2), Some(Ink::Index(3)));
        assert_eq!(seen(&e, 4, 4), Some(Ink::Index(5)));
        assert_eq!(e.page.undo_names().len(), 2, "each stroke is a step");
        assert!(e.modified());
    }

    #[test]
    fn continuous_freehand_joins_the_points_and_dotted_leaves_gaps() {
        let mut e = editor();
        e.fg = 2;
        e.select_tool(Tool::Continuous);
        e.press((1, 1), Button::Left, Mods::default());
        e.drag((9, 1), Mods::default());
        e.release((9, 1), Mods::default());
        assert!((1..=9).all(|x| seen(&e, x, 1) == Some(Ink::Index(2))));
        e.select_tool(Tool::Dotted);
        e.press((1, 5), Button::Left, Mods::default());
        e.drag((9, 5), Mods::default());
        e.release((9, 5), Mods::default());
        assert_eq!(seen(&e, 1, 5), Some(Ink::Index(2)));
        assert_eq!(seen(&e, 5, 5), Some(Ink::Index(0)), "dotted stamps only where the pointer was");
    }

    #[test]
    fn each_shape_tool_draws_what_raster_gives_for_the_same_points() {
        let cases: Vec<(Tool, Pt, Pt, Vec<Pt>)> = vec![
            (Tool::Line, (2, 2), (12, 6), raster::line((2, 2), (12, 6))),
            (Tool::Rectangle(Style::Outline), (3, 3), (10, 8), raster::rectangle((3, 3), (10, 8)).outline),
            (Tool::Rectangle(Style::Filled), (3, 3), (10, 8), raster::rectangle((3, 3), (10, 8)).fill),
            (Tool::Circle(Style::Outline), (20, 15), (25, 15), raster::circle((20, 15), 5).outline),
            (Tool::Circle(Style::Filled), (20, 15), (20, 21), raster::circle((20, 15), 6).fill),
            (Tool::Ellipse(Style::Outline), (20, 15), (27, 18), raster::ellipse((20, 15), 7, 3, 0.0).outline),
            (Tool::Ellipse(Style::Filled), (20, 15), (27, 18), raster::ellipse((20, 15), 7, 3, 0.0).fill),
        ];
        for (tool, a, b, expected) in cases {
            let mut e = editor();
            e.fg = 4;
            e.select_tool(tool);
            e.press(a, Button::Left, Mods::default());
            e.drag(b, Mods::default());
            assert!(e.page.undo_names().is_empty(), "nothing is painted until the button is let go");
            e.release(b, Mods::default());
            let got: std::collections::BTreeSet<Pt> = (0..40).flat_map(|x| (0..30).map(move |y| (x, y))).filter(|&(x, y)| seen(&e, x, y) == Some(Ink::Index(4))).collect();
            let want: std::collections::BTreeSet<Pt> = expected.into_iter().collect();
            assert_eq!(got, want, "{tool:?}");
            assert_eq!(e.page.undo_names().len(), 1);
        }
    }

    #[test]
    fn a_filled_and_outlined_shape_has_both_colours() {
        let mut e = editor();
        e.fg = 6;
        e.bg = 2;
        e.select_tool(Tool::Rectangle(Style::Both));
        e.press((2, 2), Button::Left, Mods::default());
        e.release((8, 8), Mods::default());
        assert_eq!(seen(&e, 2, 5), Some(Ink::Index(6)), "the edge in the button's colour");
        assert_eq!(seen(&e, 5, 5), Some(Ink::Index(2)), "the inside in the other");
    }

    #[test]
    fn shift_makes_squares_and_circles_and_straight_lines() {
        let shift = Mods { shift: true, ..Mods::default() };
        let mut e = editor();
        e.select_tool(Tool::Rectangle(Style::Filled));
        e.press((2, 2), Button::Left, Mods::default());
        e.release((9, 4), shift);
        assert!(seen(&e, 9, 9).is_some() && seen(&e, 2, 9).is_some(), "a square 8 wide");
        let mut e = editor();
        e.select_tool(Tool::Ellipse(Style::Filled));
        e.press((20, 15), Button::Left, Mods::default());
        e.release((26, 17), shift);
        assert_eq!(seen(&e, 20, 21).is_some(), seen(&e, 26, 15).is_some());
        let mut e = editor();
        e.select_tool(Tool::Line);
        e.press((2, 2), Button::Left, Mods::default());
        e.release((12, 4), shift);
        assert!((2..=12).all(|x| seen(&e, x, 2) == Some(Ink::Index(1))), "horizontal");
    }

    #[test]
    fn ctrl_leaves_traces_of_the_shape() {
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        let mut e = editor();
        e.select_tool(Tool::Rectangle(Style::Outline));
        e.press((2, 2), Button::Left, ctrl);
        e.drag((6, 6), ctrl);
        e.drag((10, 10), ctrl);
        e.release((10, 10), ctrl);
        assert_eq!(seen(&e, 6, 2), Some(Ink::Index(1)), "the middle size is still there");
        assert_eq!(seen(&e, 10, 2), Some(Ink::Index(1)));
        assert_eq!(e.page.undo_names().len(), 1, "all one step");
    }

    #[test]
    fn the_polygon_closes_on_the_first_corner_with_enter_and_with_space() {
        let click = |e: &mut Editor, p: Pt| {
            e.press(p, Button::Left, Mods::default());
            e.release(p, Mods::default());
        };
        let mut e = editor();
        e.select_tool(Tool::Polygon(Style::Outline));
        for p in [(5, 5), (20, 5), (20, 20)] {
            click(&mut e, p);
        }
        assert!(e.page.undo_names().is_empty());
        // Near the start closes it.
        click(&mut e, (6, 6));
        assert!(e.gesture == Gesture::Idle);
        let want: std::collections::BTreeSet<Pt> = raster::polygon(&[(5, 5), (20, 5), (20, 20)]).outline.into_iter().collect();
        let got: std::collections::BTreeSet<Pt> = (0..40).flat_map(|x| (0..30).map(move |y| (x, y))).filter(|&(x, y)| seen(&e, x, y) == Some(Ink::Index(1))).collect();
        assert_eq!(got, want);
        // Enter finishes too.
        let mut e = editor();
        e.select_tool(Tool::Polygon(Style::Filled));
        for p in [(5, 5), (20, 5), (20, 20)] {
            click(&mut e, p);
        }
        assert!(e.enter());
        assert!(seen(&e, 15, 8).is_some(), "filled inside");
        // Space closes, Esc gives up.
        let mut e = editor();
        e.select_tool(Tool::Polygon(Style::Outline));
        for p in [(5, 5), (20, 5), (20, 20)] {
            click(&mut e, p);
        }
        assert!(e.space());
        assert_eq!(e.page.undo_names().len(), 1);
        let mut e = editor();
        e.select_tool(Tool::Polygon(Style::Outline));
        click(&mut e, (5, 5));
        click(&mut e, (20, 5));
        e.cancel();
        assert!(e.page.undo_names().is_empty() && e.gesture == Gesture::Idle);
    }

    #[test]
    fn backspace_takes_the_last_corner_away() {
        let mut e = editor();
        e.select_tool(Tool::Polygon(Style::Outline));
        for p in [(5, 5), (20, 5), (20, 20)] {
            e.press(p, Button::Left, Mods::default());
            e.release(p, Mods::default());
        }
        e.remove_corner();
        match &e.gesture {
            Gesture::Polygon { corners, .. } => assert_eq!(corners, &[(5, 5), (20, 5)]),
            other => panic!("{other:?}"),
        }
        e.remove_corner();
        e.remove_corner();
        assert_eq!(e.gesture, Gesture::Idle);
    }

    #[test]
    fn a_curve_is_placed_and_then_bent() {
        let mut e = editor();
        e.select_tool(Tool::Curve);
        e.press((2, 15), Button::Left, Mods::default());
        e.drag((30, 15), Mods::default());
        e.release((30, 15), Mods::default());
        assert!(matches!(e.gesture, Gesture::Bend { .. }));
        e.drag((16, 5), Mods::default());
        e.press((16, 5), Button::Left, Mods::default());
        e.release((16, 5), Mods::default());
        assert_eq!(e.gesture, Gesture::Idle);
        assert!(seen(&e, 16, 5).is_some(), "the curve goes through where it was bent to");
        assert!(seen(&e, 2, 15).is_some() && seen(&e, 30, 15).is_some());
        assert_eq!(e.page.undo_names().len(), 1);
    }

    #[test]
    fn fill_takes_the_area_by_layer_or_by_what_is_seen() {
        let mut e = editor();
        e.select_tool(Tool::Rectangle(Style::Outline));
        e.press((5, 5), Button::Left, Mods::default());
        e.release((15, 15), Mods::default());
        e.fg = 6;
        e.select_tool(Tool::Fill);
        e.press((10, 10), Button::Left, Mods::default());
        assert_eq!(seen(&e, 10, 10), Some(Ink::Index(6)));
        assert_eq!(seen(&e, 5, 5), Some(Ink::Index(1)), "the edge holds it in");
        assert_eq!(seen(&e, 1, 1), Some(Ink::Index(0)));
        // Right fills in the background colour, and undo puts it back.
        e.bg = 3;
        e.press((1, 1), Button::Right, Mods::default());
        assert_eq!(seen(&e, 30, 28), Some(Ink::Index(3)));
        e.undo();
        assert_eq!(seen(&e, 30, 28), Some(Ink::Index(0)));
    }

    #[test]
    fn the_eyedropper_picks_and_the_tool_returns() {
        let mut e = editor();
        e.fg = 5;
        e.select_tool(Tool::Dotted);
        e.press((3, 3), Button::Left, Mods::default());
        e.release((3, 3), Mods::default());
        e.fg = 2;
        e.key_char(',');
        assert_eq!(e.tool, Tool::Eyedropper);
        e.press((3, 3), Button::Left, Mods::default());
        assert_eq!(e.fg, 5);
        assert_eq!(e.tool, Tool::Dotted);
        e.key_char(',');
        e.press((30, 20), Button::Right, Mods::default());
        assert_eq!(e.bg, 0);
    }

    #[test]
    fn brushes_have_sizes_and_size_is_dragged_out() {
        let mut e = editor();
        assert_eq!(e.brush().stamp((5, 5)).len(), 1);
        e.select_brush(2);
        assert_eq!(e.brush_size, 4);
        e.key_char('=');
        assert_eq!(e.brush().stamp((10, 10)).len(), 25);
        e.key_char('.');
        assert_eq!((e.brush_index, e.brush_size), (0, 1));
        e.select_brush(5);
        e.sizing = true;
        e.press((10, 10), Button::Right, Mods::default());
        e.drag((16, 14), Mods::default());
        e.release((16, 14), Mods::default());
        assert_eq!(e.brush_size, 7);
        assert!(!e.sizing);
        // The pixel patterns are separate dots.
        assert_eq!(brush_of(BrushShape::Dots3, 5).stamp((10, 10)).len(), 3);
        assert_eq!(brush_of(BrushShape::Dots5, 5).stamp((10, 10)).len(), 5);
    }

    #[test]
    fn undo_redo_and_u_clear_and_history() {
        let mut e = editor();
        e.select_tool(Tool::Rectangle(Style::Filled));
        e.press((2, 2), Button::Left, Mods::default());
        e.release((8, 8), Mods::default());
        e.select_tool(Tool::Line);
        e.press((10, 10), Button::Left, Mods::default());
        e.release((20, 10), Mods::default());
        assert_eq!(e.steps().0, ["Original", "Filled rectangle", "Line"]);
        e.key_char('u');
        assert_eq!(seen(&e, 15, 10), Some(Ink::Index(0)));
        e.key_char('u');
        assert_eq!(seen(&e, 15, 10), Some(Ink::Index(1)), "u again redoes");
        e.go_to_step(1);
        assert_eq!((seen(&e, 15, 10), seen(&e, 4, 4)), (Some(Ink::Index(0)), Some(Ink::Index(1))));
        assert_eq!(e.steps().1, 1);
        e.go_to_step(0);
        assert_eq!(seen(&e, 4, 4), Some(Ink::Index(0)));
        e.go_to_step(2);
        assert_eq!(seen(&e, 15, 10), Some(Ink::Index(1)));
        e.bg = 4;
        assert!(e.clear());
        assert_eq!(seen(&e, 4, 4), Some(Ink::Index(4)));
        assert!(e.undo());
        assert_eq!(seen(&e, 4, 4), Some(Ink::Index(1)));
    }

    #[test]
    fn layer_actions_are_steps_that_undo() {
        let mut e = editor();
        e.new_layer();
        assert_eq!((e.page.layers.len(), e.page.current), (2, 1));
        e.select_tool(Tool::Dotted);
        e.press((3, 3), Button::Left, Mods::default());
        e.release((3, 3), Mods::default());
        assert_eq!(e.page.layers[0].ink_at(3, 3), Some(Ink::Index(0)));
        e.duplicate_layer();
        assert_eq!(e.page.layers.len(), 3);
        assert!(e.merge_down(2));
        assert_eq!(e.page.layers.len(), 2);
        e.undo();
        assert_eq!(e.page.layers.len(), 3);
        e.undo();
        e.undo();
        assert_eq!(e.page.layers.len(), 2);
        assert!(e.move_layer(0, 1));
        assert!(e.delete_layer(0));
        assert_eq!(e.page.layers.len(), 1);
        assert!(!e.delete_layer(0), "the last one stays");
    }

    #[test]
    fn keys_choose_tools_as_deluxe_paint_does() {
        let mut e = editor();
        for (key, tool) in [
            ('s', Tool::Dotted),
            ('d', Tool::Continuous),
            ('D', Tool::FilledFreehand(Style::Filled)),
            ('v', Tool::Line),
            ('q', Tool::Curve),
            ('f', Tool::Fill),
            ('r', Tool::Rectangle(Style::Outline)),
            ('R', Tool::Rectangle(Style::Filled)),
            ('c', Tool::Circle(Style::Outline)),
            ('C', Tool::Circle(Style::Filled)),
            ('e', Tool::Ellipse(Style::Outline)),
            ('E', Tool::Ellipse(Style::Filled)),
        ] {
            e.key_char(key);
            assert_eq!(e.tool, tool, "{key}");
        }
        e.key_alt('e');
        assert_eq!(e.tool, Tool::Ellipse(Style::Both));
        assert_eq!(e.key_char('m'), Some(Ask::Magnify));
        e.key_char(']');
        assert_eq!(e.fg, 2);
        e.key_char('}');
        assert_eq!(e.bg, 1);
    }

    #[test]
    fn zoom_steps_and_panels() {
        let mut v = View::default();
        v.zoom_step(true);
        assert_eq!(v.zoom, 3.0);
        v.zoom_step(false);
        v.zoom_step(false);
        v.zoom_step(false);
        assert_eq!(v.zoom, 1.0);
        v.toggle_toolbox();
        assert!(v.toolbox_hidden && v.title_hidden);
        v.toggle_toolbox();
        assert!(!v.toolbox_hidden);
        v.toggle_all_panels();
        assert!(v.toolbox_hidden && v.title_hidden);
        v.toggle_all_panels();
        assert!(!v.toolbox_hidden);
    }
}

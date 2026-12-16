//! Formatted text, drawn as it reads, with a caret in it. It knows nothing of Markdown: a document is a list of
//! blocks (a paragraph, a heading, a box of code, a rule...), each made of runs of text. Every run remembers the
//! characters of the block's source it came from, so the caret, a click, a selection and an edit all go through a
//! map between what's drawn and what's stored. Markup that isn't drawn (a run can be hidden until the caret comes
//! near it) simply has no width on the screen, and the map steps over it.
//!
//! Visual Markdown editing is the first user (`visual_md`); visual RTF will be the second, making the same blocks
//! from its own document.

use crate::theme;
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Stroke, TextFormat, Vec2, text::{CCursor, LayoutJob}};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Room each side of the page.
pub const MARGIN: f32 = 12.0;
/// How far in each list level goes, and each quote.
pub const INDENT: f32 = 18.0;
pub const QUOTE: f32 = 12.0;
/// The size of body text, and of code.
pub const BODY: f32 = 14.0;
pub const CODE: f32 = 13.0;
/// The space egui leaves between things, which the preview's look depends on.
pub const ITEM_GAP: f32 = 3.0;
/// The gap between a list's marker and its text.
const MARKER_GAP: f32 = 8.0;
/// Room round the text in a box.
const BOX_PAD: f32 = 6.0;

/// How big a heading's text is.
pub fn heading_size(level: u8) -> f32 {
    match level {
        1 => 24.0,
        2 => 20.0,
        3 => 17.0,
        _ => 15.0,
    }
}

/// How a run of text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub strong: bool,
    pub italic: bool,
    /// Code in a line of text: fixed width, on a background.
    pub code: bool,
    /// Fixed width only, as in a box of code.
    pub mono: bool,
    pub strike: bool,
    pub linked: bool,
    /// Markup being shown: faint.
    pub dim: bool,
    pub colour: Option<Color32>,
    /// Underlined (a link is underlined too).
    pub underline: bool,
    /// A marker pen's colour behind the text.
    pub highlight: Option<Color32>,
    /// Which kind of face, for text that says (a word processor's fonts); the rest is in the page's own face.
    pub face: Face,
    /// The size in half points, or 0 for the block's own.
    pub half_points: u16,
    /// Raised (1) or lowered (-1) and smaller.
    pub script: i8,
}

/// The kinds of face formatted text can ask for. Limoniter has a proportional face and a fixed one, and a serif one
/// where the computer has a font for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    #[default]
    Sans,
    Serif,
    Fixed,
}

/// How many screen pixels a point is (a point is 1/72 inch, a screen is taken to be 96 to the inch).
pub const PIXELS_PER_POINT: f32 = 4.0 / 3.0;

static HAS_SERIF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SERIF_FAMILY: &str = "limoniter-serif";

/// Adds a serif font for text that asks for one, if the computer has one of the usual ones. Without it, serif text is
/// drawn in the proportional face.
pub fn add_serif_font(fonts: &mut egui::FontDefinitions) {
    let candidates = [
        r"C:\Windows\Fonts\times.ttf",
        r"C:\Windows\Fonts\georgia.ttf",
        "/mnt/c/Windows/Fonts/times.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSerif.ttf",
        "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
    ];
    let Some(bytes) = candidates.iter().find_map(|path| std::fs::read(path).ok()) else {
        return;
    };
    fonts.font_data.insert(SERIF_FAMILY.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
    let mut family = vec![SERIF_FAMILY.to_string()];
    family.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name(SERIF_FAMILY.into()), family);
    HAS_SERIF.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn serif_family() -> Option<FontFamily> {
    HAS_SERIF.load(std::sync::atomic::Ordering::Relaxed).then(|| FontFamily::Name(SERIF_FAMILY.into()))
}

/// What a `Look` is drawn as. The preview draws its spans through this too, so the two never differ.
pub fn text_format(look: Look, size: f32, heading: bool) -> TextFormat {
    let bold_family = crate::preview::bold_family();
    let bold = (look.strong || heading) && bold_family.is_some();
    let fixed = look.code || look.mono || look.face == Face::Fixed;
    let family = if fixed {
        FontFamily::Monospace
    } else if let (true, Some(family)) = (bold, bold_family) {
        family
    } else if let (Face::Serif, Some(family)) = (look.face, serif_family()) {
        family
    } else {
        FontFamily::Proportional
    };
    let color: Color32 = if let Some(colour) = look.colour {
        colour
    } else if look.dim {
        theme::text_faint()
    } else if look.linked {
        theme::accent()
    } else if look.strong || heading {
        theme::strong_text()
    } else {
        theme::text()
    };
    let size = if look.half_points > 0 { f32::from(look.half_points) / 2.0 * PIXELS_PER_POINT } else { size };
    let size = if look.script != 0 { size * 0.65 } else { size };
    let line = Stroke::new(1.0, color);
    TextFormat {
        font_id: FontId::new(if look.code { size - 1.0 } else { size }, family),
        color,
        italics: look.italic,
        underline: if (look.linked && !look.dim) || look.underline { line } else { Stroke::NONE },
        strikethrough: if look.strike { line } else { Stroke::NONE },
        background: if let Some(pen) = look.highlight { pen } else if look.code { theme::ruler_back() } else { Color32::TRANSPARENT },
        valign: match look.script.signum() {
            1 => egui::Align::TOP,
            -1 => egui::Align::BOTTOM,
            _ => egui::Align::BOTTOM,
        },
        ..TextFormat::default()
    }
}

/// A kind of formatting that wraps text in the source, for the bar to show and to take off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
}

/// Where a format begins and ends in a block's source, and how long its marks are either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub format: Format,
    pub start: usize,
    pub end: usize,
    pub open: usize,
    pub close: usize,
}

/// What shows in place of a run while the caret is away from it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Conceal {
    /// The stretch of the block's source that, when the selection touches it, brings the run back as it is written.
    pub zone: (usize, usize),
    /// What's drawn instead: nothing, or a stand-in such as a tick box.
    pub instead: String,
}

/// A stretch of a block's source, with how it's drawn.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    /// Characters into the block's source.
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub look: Look,
    /// Where a click on it goes, for a link.
    pub link: Option<String>,
    /// A tick box: whether it's ticked.
    pub task: Option<bool>,
    /// Always drawn as this, whatever the source says (a tab as spaces, a line break inside a paragraph as a space).
    pub replace: Option<String>,
    pub conceal: Option<Conceal>,
    /// Markup: faint when it shows.
    pub mark: bool,
    /// The caret steps over it whole rather than stopping inside.
    pub atomic: bool,
    /// Part of the code in a box of code, coloured as its language.
    pub content: bool,
    /// A formula in the line of text (TeX, without its dollar signs), drawn in place of the source while the caret is
    /// away from it.
    pub maths: Option<String>,
}

impl Run {
    pub fn new(start: usize, text: &str, look: Look) -> Self {
        Self { start, end: start + text.chars().count(), text: text.to_string(), look, link: None, task: None, replace: None, conceal: None, mark: false, atomic: false, content: false, maths: None }
    }

    /// Whether the selection (as a stretch of this block's source) brings the run out of hiding.
    fn revealed(&self, touched: Option<(usize, usize)>) -> bool {
        match (&self.conceal, touched) {
            (Some(conceal), Some((from, to))) => from <= conceal.zone.1 && to >= conceal.zone.0,
            _ => false,
        }
    }

    fn shown(&self, touched: Option<(usize, usize)>) -> Shown<'_> {
        if let Some(text) = &self.replace {
            return Shown::Replace(text);
        }
        match &self.conceal {
            Some(conceal) if !self.revealed(touched) => {
                if conceal.instead.is_empty() {
                    Shown::Hidden
                } else {
                    Shown::Replace(&conceal.instead)
                }
            }
            _ => Shown::Source,
        }
    }
}

enum Shown<'a> {
    Source,
    Replace(&'a str),
    Hidden,
}

/// What a block is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// A paragraph (heading 0) or a heading of a level.
    Text { heading: u8 },
    /// Code in a box, coloured as this language.
    Code(Option<String>),
    /// Source text drawn as it is written, in a box: what isn't understood is kept like this.
    Raw,
    /// Settings at the top of a file, in a small faint box.
    Front,
    /// A line with nothing in it. It has no height until the caret comes to it.
    Blank,
    Rule,
    /// A picture beside the file: its path and the words standing for it.
    Picture { path: String, alt: String },
    Table,
    /// A picture kept in the document itself, known by an id and its size in screen pixels. The caller draws it.
    Image { id: u64, width: u32, height: u32 },
    /// Source that is drawn as a picture of what it says (a diagram, a formula) by the caller. The source shows in a box
    /// above the picture while the caret is in it, and is hidden otherwise. The word says what the source is.
    Figure { what: String, source: String },
}

/// How the text of a paragraph lies on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Centre,
    Right,
    Justified,
}

/// A paragraph's own layout, for text that has it (a word processor's page). Without it a block is spaced as the
/// Markdown preview spaces things.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParaStyle {
    pub align: TextAlign,
    /// How far in the text is from the left and the right of the page, and how much further the first line goes (it
    /// goes back out, for a hanging indent), in screen pixels.
    pub left: f32,
    pub right: f32,
    pub first: f32,
    /// The space above and below, and the line spacing as a multiple of the font's own (0 for as it comes).
    pub before: f32,
    pub after: f32,
    pub line: f32,
    /// The size of the paragraph's mark, which gives an empty paragraph its height, in screen pixels.
    pub size: f32,
    /// The colour of a list's marker; transparent for the page's own.
    pub ink: Color32,
}

impl Default for ParaStyle {
    fn default() -> Self {
        Self { align: TextAlign::Left, left: 0.0, right: 0.0, first: 0.0, before: 0.0, after: 0.0, line: 0.0, size: 0.0, ink: Color32::TRANSPARENT }
    }
}

impl Hash for ParaStyle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.align.hash(state);
        self.ink.to_array().hash(state);
        for number in [self.left, self.right, self.first, self.before, self.after, self.line, self.size] {
            number.to_bits().hash(state);
        }
    }
}

#[derive(Clone, Debug)]
pub struct RichBlock {
    pub kind: BlockKind,
    /// The lines of the document it comes from.
    pub first_line: usize,
    pub last_line: usize,
    /// Together they are all of the block's source: `runs[n].end == runs[n + 1].start`.
    pub runs: Vec<Run>,
    /// How many lists it's inside, and how many quotes.
    pub indent: usize,
    pub quote: usize,
    /// A bullet or number for the first paragraph of a list item, and the run that is its mark in the source: when
    /// that run shows, the marker is part of the text and isn't drawn separately.
    pub marker: Option<(String, Option<usize>)>,
    pub spans: Vec<Span>,
    /// A table's cells, to draw as a grid.
    pub rows: Vec<Vec<Vec<crate::preview::Span>>>,
    /// The paragraph's own layout, for formatted text that has its own.
    pub para: Option<ParaStyle>,
    /// Stands for its content, so what was laid out for one block can be used for another that reads the same.
    pub id: u64,
}

impl RichBlock {
    pub fn new(kind: BlockKind, first_line: usize, last_line: usize, runs: Vec<Run>) -> Self {
        Self { kind, first_line, last_line, runs, indent: 0, quote: 0, marker: None, spans: Vec::new(), rows: Vec::new(), para: None, id: 0 }
    }

    /// Works out `id`, once the block is complete.
    pub fn seal(mut self) -> Self {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.kind.hash(&mut hasher);
        self.runs.hash(&mut hasher);
        (self.indent, self.quote, &self.marker, &self.para).hash(&mut hasher);
        self.id = hasher.finish();
        self
    }

    /// How many characters of source there are.
    pub fn len(&self) -> usize {
        self.runs.last().map_or(0, |run| run.end)
    }

    fn heading(&self) -> u8 {
        match self.kind {
            BlockKind::Text { heading } => heading,
            _ => 0,
        }
    }

    /// The text size.
    fn size(&self) -> f32 {
        if let Some(para) = self.para.filter(|para| para.size > 0.0) {
            return para.size;
        }
        match self.kind {
            BlockKind::Text { heading: 0 } => BODY,
            BlockKind::Text { heading } => heading_size(heading),
            BlockKind::Front => 12.0,
            _ => CODE,
        }
    }

    /// Whether the source is what's drawn, rather than something made from it (a rule, a picture, a table's grid).
    fn object(&self) -> bool {
        matches!(self.kind, BlockKind::Rule | BlockKind::Picture { .. } | BlockKind::Image { .. } | BlockKind::Table | BlockKind::Figure { .. })
    }

    /// A place the caret can stop at: one inside a mark that's stepped over whole goes to the mark's nearer edge (a
    /// click between the two stars of `**` that are showing, say).
    pub fn snap_out(&self, at: usize) -> usize {
        for run in &self.runs {
            if run.atomic && run.start < at && at < run.end {
                return if at - run.start <= run.end - at { run.start } else { run.end };
            }
        }
        at
    }

    /// If the caret would stop inside a run it steps over whole, where it goes instead, going this way.
    pub fn step_over(&self, at: usize, forward: bool) -> usize {
        for run in &self.runs {
            if run.atomic && run.start < at && at < run.end {
                return if forward { run.end } else { run.start };
            }
        }
        at
    }

    /// The formats a place is inside of or against.
    pub fn formats_at(&self, at: usize) -> Vec<Format> {
        let mut found = Vec::new();
        for span in &self.spans {
            if span.start <= at && at <= span.end && !found.contains(&span.format) {
                found.push(span.format);
            }
        }
        found
    }
}

/// One drawn stretch against the source stretch it came from.
#[derive(Clone, Copy, Debug)]
struct Piece {
    src: (usize, usize),
    disp: (usize, usize),
    linear: bool,
    run: usize,
}

/// The rectangles a stretch of a galley's text takes up (counting every character drawn), one for each row it's on.
pub fn text_rects(galley: &egui::Galley, from: usize, to: usize) -> Vec<Rect> {
    let mut rects = Vec::new();
    let mut start = 0;
    for placed in &galley.rows {
        let end = start + usize::from(placed.row.char_count_excluding_newline());
        if to >= start && from <= end {
            let (a, b) = (from.max(start) - start, to.min(end) - start);
            let (left, right) = (placed.row.x_offset(a.into()), placed.row.x_offset(b.into()));
            if right > left {
                rects.push(Rect::from_min_max(Pos2::new(placed.pos.x + left, placed.pos.y), Pos2::new(placed.pos.x + right, placed.pos.y + placed.row.height())));
            }
        }
        start += usize::from(placed.char_count_including_newline());
    }
    rects
}

/// Where the baseline is, from the galley's top left, at the character (counting every character) and its left edge.
pub fn glyph_baseline(galley: &egui::Galley, index: usize) -> Option<(f32, f32)> {
    let mut at = 0;
    for placed in &galley.rows {
        let count = placed.row.glyphs.len();
        if index < at + count {
            let glyph = &placed.row.glyphs[index - at];
            return Some((placed.pos.x + glyph.pos.x, placed.pos.y + glyph.pos.y));
        }
        at += usize::from(placed.char_count_including_newline());
    }
    None
}

/// A block as laid out for a width, with the map between what's drawn and its source.
pub struct Laid {
    pub galley: Arc<egui::Galley>,
    pieces: Vec<Piece>,
    /// Where the galley is, from the block's top left.
    pub text_pos: Vec2,
    pub boxed: Option<Rect>,
    pub marker: Option<(Arc<egui::Galley>, Pos2)>,
    pub height: f32,
    /// Where an object (the rule, the picture, the grid) starts below the block's top, and how tall it is.
    pub object_top: f32,
    pub object_height: f32,
    pub row_height: f32,
    pub display_len: usize,
    /// Whether the source is showing: true for text, and for an object only while the caret is in it.
    pub shows_source: bool,
    /// How wide the block is, from the page's left edge.
    pub width: f32,
    /// The caret was put at the end of a row that wraps, and is to be drawn there, not at the start of the next row.
    pub end_of_row: bool,
    /// Where the line under a heading of level 1 or 2 goes, from the block's top.
    pub heading_rule: Option<f32>,
    /// How far down the bars of a quote go.
    pub bar_height: f32,
    /// Formulas in the line of text: the place in what's drawn where the room for each is, and the formula.
    pub formulas: Vec<(usize, Arc<crate::maths_view::Formula>)>,
    /// A place beside hidden markup is on the near side of it, after the text before it, so that typing there carries
    /// on that text's look (as in a word processor), instead of on the far side.
    pub hug: bool,
}

/// The spaces between blocks, which make the page look as the preview does. They're what egui's own spacing adds up
/// to in the preview's way of drawing, found by measuring it.
#[derive(Clone, Copy, Debug)]
pub struct Spacing {
    /// The least height of a line of a paragraph's text, which a row in the preview has whatever it holds.
    pub row_min: f32,
    pub para_below: f32,
    pub heading_above: f32,
    /// Below a heading that has a line under it (levels 1 and 2) and one that hasn't, and how far down that line is.
    pub heading_below_rule: f32,
    pub heading_below_plain: f32,
    pub heading_rule_y: f32,
    pub code_below: f32,
    pub table_below: f32,
    pub rule_height: f32,
    /// How far down a rule's line is within its height.
    pub rule_y: f32,
    /// What a block inside a list or a quote takes in addition, for the row the preview wraps it in.
    pub nested_extra: f32,
}

impl Spacing {
    const DEFAULT: Spacing = Spacing { row_min: 0.0, para_below: 9.0, heading_above: 8.0, heading_below_rule: 16.0, heading_below_plain: 5.0, heading_rule_y: 8.0, code_below: 11.0, table_below: 6.0, rule_height: 18.0, rule_y: 6.5, nested_extra: 5.0 };
}

/// The spacing in use.
pub fn spacing() -> Spacing {
    Spacing::DEFAULT
}

/// What colours code gets, remembered by language and text so a frame doesn't colour it again.
fn code_colours(language: Option<&str>, text: &str) -> Arc<Vec<(usize, Color32)>> {
    thread_local! {
        static REMEMBERED: std::cell::RefCell<HashMap<u64, Arc<Vec<(usize, Color32)>>>> = std::cell::RefCell::new(HashMap::new());
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (language, text).hash(&mut hasher);
    let key = hasher.finish();
    if let Some(found) = REMEMBERED.with(|memory| memory.borrow().get(&key).cloned()) {
        return found;
    }
    let pieces = crate::highlight::colour_pieces(language.and_then(crate::highlight::syntax_named), text);
    let colours: Arc<Vec<(usize, Color32)>> = Arc::new(pieces.into_iter().map(|(piece, colour)| (piece.chars().count(), colour)).collect());
    REMEMBERED.with(|memory| {
        let mut memory = memory.borrow_mut();
        if memory.len() > 400 {
            memory.clear();
        }
        memory.insert(key, colours.clone());
    });
    colours
}

/// Steps along the colours of a box of code as its text is used up.
struct ColourWalk<'a> {
    colours: &'a [(usize, Color32)],
    index: usize,
    left: usize,
}

impl<'a> ColourWalk<'a> {
    fn new(colours: Option<&'a Vec<(usize, Color32)>>) -> Self {
        let colours = colours.map_or(&[][..], |c| c.as_slice());
        Self { colours, index: 0, left: colours.first().map_or(0, |c| c.0) }
    }

    /// The next `count` characters as stretches of one colour each (None where the colours have run out).
    fn take(&mut self, mut count: usize) -> Vec<(usize, Option<Color32>)> {
        let mut parts = Vec::new();
        while count > 0 {
            while self.left == 0 && self.index + 1 < self.colours.len() {
                self.index += 1;
                self.left = self.colours[self.index].0;
            }
            if self.left == 0 {
                parts.push((count, None));
                break;
            }
            let part = self.left.min(count);
            parts.push((part, Some(self.colours[self.index].1)));
            self.left -= part;
            count -= part;
        }
        parts
    }
}

/// Lays a block out for a page this wide. `touched` is the stretch of its source the selection is in or against, which
/// brings hidden markup out; `object` is how tall the rule, picture or grid is, which the caller works out.
pub fn layout(ctx: &egui::Context, block: &RichBlock, touched: Option<(usize, usize)>, width: f32, object: f32) -> Laid {
    let size = block.size();
    let heading = block.heading() > 0;
    let shows_source = match block.kind {
        BlockKind::Blank => touched.is_some(),
        _ if block.object() => block.runs.iter().any(|run| run.revealed(touched)),
        _ => true,
    };
    // A table the caret is in is its own source, in a box.
    let table_source = matches!(block.kind, BlockKind::Table) && shows_source;
    let boxed_kind = matches!(block.kind, BlockKind::Code(_) | BlockKind::Raw | BlockKind::Front) || table_source || (matches!(block.kind, BlockKind::Figure { .. }) && shows_source);

    let mut job = LayoutJob::default();
    let mut pieces = Vec::with_capacity(block.runs.len());
    let mut shown_len = 0;
    // Code is coloured as one text, so a comment or string that goes over several lines is right.
    let colours = match &block.kind {
        BlockKind::Code(language) => {
            let code: String = block.runs.iter().filter(|run| run.content).map(|run| run.text.as_str()).collect();
            Some(code_colours(language.as_deref(), &code))
        }
        _ => None,
    };
    let mut walk = ColourWalk::new(colours.as_deref());
    // A paragraph with a style of its own may start its first line further in.
    let para = block.para;
    let mut lead = para.map_or(0.0, |para| para.first.max(0.0));
    let mut formulas: Vec<(usize, Arc<crate::maths_view::Formula>)> = Vec::new();
    for (number, run) in block.runs.iter().enumerate() {
        let mut look = run.look;
        if boxed_kind {
            look.mono = true;
        }
        let shown = run.shown(touched);
        // A formula in the line is room left in the text, with the formula drawn over it.
        let stand = match (&run.maths, &shown) {
            (Some(tex), Shown::Hidden) => Some(crate::maths_view::stand_in(ctx, tex, size)),
            _ => None,
        };
        let (text, linear): (&str, bool) = match (&stand, shown) {
            (Some(stand), _) => (&stand.spaces, false),
            (None, Shown::Source) => {
                if run.mark {
                    look.dim = true;
                }
                (&run.text, true)
            }
            (None, Shown::Replace(text)) => (text, false),
            (None, Shown::Hidden) => ("", false),
        };
        let start = shown_len;
        let mut format = text_format(look, size, heading);
        if let Some(para) = para.filter(|para| para.line > 0.0) {
            format.line_height = Some(ctx.fonts_mut(|fonts| fonts.row_height(&format.font_id)) * para.line);
        }
        if let Some(stand) = &stand {
            format.font_id = FontId::proportional(stand.font_size);
            formulas.push((start, stand.formula.clone()));
        }
        let length = text.chars().count();
        if run.content && colours.is_some() {
            if linear {
                // The colours run over the text of the code runs, which this one is a stretch of.
                let mut left = text;
                for (count, colour) in walk.take(length) {
                    let cut = left.char_indices().nth(count).map_or(left.len(), |(at, _)| at);
                    let mut piece_format = format.clone();
                    if let Some(colour) = colour.filter(|_| !look.dim) {
                        piece_format.color = colour;
                    }
                    job.append(&left[..cut], std::mem::take(&mut lead), piece_format);
                    left = &left[cut..];
                }
            } else {
                walk.take(run.end - run.start);
                if !text.is_empty() {
                    job.append(text, std::mem::take(&mut lead), format);
                }
            }
        } else if !text.is_empty() {
            job.append(text, std::mem::take(&mut lead), format);
        }
        shown_len += length;
        pieces.push(Piece { src: (run.start, run.end), disp: (start, shown_len), linear: linear && length == run.end - run.start, run: number });
    }

    // Where the text goes: in from the list and quote, past a bullet if there is one.
    let left = block.indent as f32 * INDENT + block.quote as f32 * QUOTE;
    let own_left = para.map(|para| para.left.max(0.0));
    let marker_hidden = block.marker.as_ref().is_some_and(|(_, run)| run.is_none_or(|run| matches!(block.runs.get(run).map(|r| r.shown(touched)), Some(Shown::Hidden))));
    let (marker_size, marker_colour) = match para {
        Some(para) => (size, if para.ink == Color32::TRANSPARENT { theme::text_dim() } else { para.ink }),
        None => (BODY, theme::text_dim()),
    };
    let marker = block.marker.as_ref().filter(|_| marker_hidden).map(|(text, _)| ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.clone(), FontId::proportional(marker_size), marker_colour)));
    // A paragraph with its own layout puts its text where it says, and its marker in the room a hanging indent leaves.
    let text_left = match own_left {
        Some(own) => left + own,
        None => left + marker.as_ref().map_or(0.0, |galley| galley.size().x + MARKER_GAP),
    };
    let pad = if boxed_kind { BOX_PAD } else { 0.0 };
    let wrap = (width - text_left - 2.0 * pad - para.map_or(0.0, |para| para.right.max(0.0))).max(20.0);
    job.wrap.max_width = wrap;
    if let Some(para) = para {
        match para.align {
            TextAlign::Left => {}
            TextAlign::Centre => job.halign = egui::Align::Center,
            TextAlign::Right => job.halign = egui::Align::RIGHT,
            TextAlign::Justified => job.justify = true,
        }
    }
    // Centred and right-aligned rows are placed from the middle or the right edge of the room they have.
    let align_shift = match para.map(|para| para.align) {
        Some(TextAlign::Centre) => wrap / 2.0,
        Some(TextAlign::Right) => wrap,
        _ => 0.0,
    };
    let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    let row_height = ctx.fonts_mut(|fonts| fonts.row_height(&FontId::new(size, FontFamily::Proportional)));
    let blank_hidden = matches!(block.kind, BlockKind::Blank) && !shows_source;
    let sp = spacing();
    let min_row = if matches!(block.kind, BlockKind::Text { heading: 0 }) && para.is_none() { sp.row_min } else { 0.0 };
    let text_height = if blank_hidden || (block.object() && !shows_source) { 0.0 } else { galley.size().y.max(row_height).max(min_row) };

    // Space above and below, as the preview leaves it.
    let (above, below) = match &block.kind {
        BlockKind::Text { .. } | BlockKind::Blank if para.is_some() => para.map_or((0.0, 0.0), |para| (para.before, para.after)),
        BlockKind::Image { .. } => (0.0, 0.0),
        BlockKind::Text { heading: 0 } => (0.0, sp.para_below),
        BlockKind::Text { heading } => (sp.heading_above, if *heading <= 2 { sp.heading_below_rule } else { sp.heading_below_plain }),
        BlockKind::Code(_) | BlockKind::Raw | BlockKind::Front => (0.0, sp.code_below),
        BlockKind::Table => (0.0, sp.table_below),
        BlockKind::Rule | BlockKind::Picture { .. } => (0.0, 0.0),
        BlockKind::Figure { .. } => (0.0, sp.code_below),
        BlockKind::Blank => (0.0, 0.0),
    };
    let boxed = boxed_kind.then(|| Rect::from_min_size(Pos2::new(left, above), Vec2::new((width - left).max(0.0), text_height + 2.0 * pad)));
    let object_top = above + text_height + 2.0 * pad;
    let object_height = if block.object() && !table_source { object } else { 0.0 };
    let extra = if (block.indent > 0 || block.quote > 0) && !blank_hidden { sp.nested_extra } else { 0.0 };
    let height = if blank_hidden { 0.0 } else { object_top + object_height + below + extra };
    // The marker of a list item goes where the hanging indent starts, if the paragraph says where that is.
    let marker_x = match para {
        Some(para) => (left + para.left + para.first.min(0.0)).max(0.0),
        None => left,
    };
    let marker = marker.map(|galley| (galley, Pos2::new(marker_x, above)));
    Laid { display_len: shown_len, galley, pieces, text_pos: Vec2::new(text_left + pad + align_shift, above + pad), boxed, marker, height, object_top, object_height, row_height, shows_source, width, end_of_row: false, bar_height: height - extra, formulas, hug: block.para.is_some(), heading_rule: matches!(block.kind, BlockKind::Text { heading: 1 | 2 }).then_some(above + text_height + sp.heading_rule_y) }
}

/// A rough height for a block not yet laid out.
pub fn estimate(block: &RichBlock, width: f32) -> f32 {
    let chars: usize = block.runs.iter().map(|run| run.text.chars().count()).sum();
    let lines = block.last_line + 1 - block.first_line;
    let room = (width - block.indent as f32 * INDENT - block.quote as f32 * QUOTE).max(100.0);
    match &block.kind {
        BlockKind::Blank => 0.0,
        BlockKind::Rule => spacing().rule_height,
        BlockKind::Picture { .. } => 120.0,
        BlockKind::Image { height, .. } => *height as f32,
        BlockKind::Figure { .. } => 140.0,
        BlockKind::Table => 24.0 * lines as f32,
        BlockKind::Code(_) | BlockKind::Raw | BlockKind::Front => 17.0 * lines.saturating_sub(2).max(1) as f32 + 12.0 + 9.0,
        BlockKind::Text { heading } => {
            let size = if *heading == 0 { BODY } else { heading_size(*heading) };
            let rows = ((chars as f32 * size * 0.5) / room).ceil().max(1.0);
            rows * (size * 1.3) + if *heading == 0 { 7.0 } else { 20.0 }
        }
    }
}

impl Laid {
    fn piece_for_display(&self, d: usize) -> Option<&Piece> {
        // The last, so a place beside hidden markup is the far side of it.
        self.pieces.iter().rev().find(|p| p.disp.0 <= d && d <= p.disp.1)
    }

    /// Where a place in what's drawn is in the source. Beside hidden markup it's on the far side of it.
    pub fn source_at(&self, display: usize) -> usize {
        let display = display.min(self.display_len);
        if self.hug && display > 0
            && let Some(piece) = self.pieces.iter().find(|p| p.disp.0 < display && display <= p.disp.1)
        {
            if piece.linear {
                return piece.src.0 + (display - piece.disp.0);
            }
            return if display == piece.disp.1 || (display - piece.disp.0) * 2 > piece.disp.1 - piece.disp.0 { piece.src.1 } else { piece.src.0 };
        }
        let Some(piece) = self.piece_for_display(display) else {
            return self.pieces.last().map_or(0, |p| p.src.1);
        };
        if piece.linear {
            return piece.src.0 + (display - piece.disp.0);
        }
        let span = piece.disp.1 - piece.disp.0;
        if span == 0 {
            piece.src.1
        } else if (display - piece.disp.0) * 2 <= span {
            piece.src.0
        } else {
            piece.src.1
        }
    }

    /// Where a place in the source is in what's drawn. Inside markup that isn't drawn, it's where that is.
    pub fn display_at(&self, source: usize) -> usize {
        let Some(piece) = self.pieces.iter().find(|p| p.src.0 <= source && source <= p.src.1) else {
            return self.display_len;
        };
        if piece.linear {
            return piece.disp.0 + (source - piece.src.0);
        }
        let span = piece.src.1 - piece.src.0;
        if span == 0 || (source - piece.src.0) * 2 < span { piece.disp.0 } else { piece.disp.1 }
    }

    /// Where the baseline is, from the galley's top left, at the character drawn at a place (its left edge).
    fn glyph_baseline(&self, display: usize) -> Option<Pos2> {
        glyph_baseline(&self.galley, display).map(|(x, y)| Pos2::new(x, y))
    }

    /// The words that are drawn, for checking spelling: the text as it's drawn with everything that isn't prose (code,
    /// markup that's showing, formulas, tick boxes) made into spaces, so that the marks the checker gives line up with
    /// the drawing.
    pub fn prose(&self, block: &RichBlock) -> String {
        let mut chars: Vec<char> = self.galley.text().chars().collect();
        for piece in &self.pieces {
            let Some(run) = block.runs.get(piece.run) else { continue };
            if run.look.code || run.look.mono || run.mark || run.maths.is_some() || run.task.is_some() || run.replace.is_some() {
                for c in chars.iter_mut().take(piece.disp.1).skip(piece.disp.0) {
                    *c = ' ';
                }
            }
        }
        chars.into_iter().collect()
    }

    /// The run that's drawn at a place in what's drawn.
    pub fn run_at_display(&self, display: usize) -> Option<usize> {
        self.pieces.iter().find(|p| p.disp.0 < p.disp.1 && p.disp.0 <= display && display < p.disp.1).map(|p| p.run)
    }

    fn row_starts(&self) -> Vec<usize> {
        let mut at = 0;
        let mut starts = Vec::with_capacity(self.galley.rows.len());
        for row in &self.galley.rows {
            starts.push(at);
            at += usize::from(row.char_count_including_newline());
        }
        starts
    }

    /// The row a place in what's drawn is on.
    fn row_of(&self, display: usize) -> usize {
        if self.galley.rows.is_empty() {
            return 0;
        }
        let at = self.galley.layout_from_cursor(self.cursor(display));
        at.row.min(self.galley.rows.len() - 1)
    }

    /// A place in what's drawn as a cursor. Where a row wraps, the place is the start of the next row, unless the
    /// caret was sent to the end of the row.
    fn cursor(&self, display: usize) -> CCursor {
        CCursor { index: display.min(self.display_len).into(), prefer_next_row: !self.end_of_row }
    }

    #[cfg(test)]
    pub fn row_count(&self) -> usize {
        self.galley.rows.len().max(1)
    }

    /// The row a place in the source is on, counting from the block's first.
    #[cfg(test)]
    pub fn row_at(&self, source: usize) -> usize {
        self.row_of(self.display_at(source))
    }

    /// Where the caret is, from the block's top left: a thin rectangle.
    pub fn caret_rect(&self, source: usize) -> Rect {
        let display = self.display_at(source);
        let mut rect = if self.galley.rows.is_empty() { Rect::from_min_size(Pos2::ZERO, Vec2::new(0.0, self.row_height)) } else { self.galley.pos_from_cursor(self.cursor(display)) };
        rect = rect.translate(self.text_pos);
        if rect.height() < 1.0 {
            rect.max.y = rect.min.y + self.row_height;
        }
        rect
    }

    /// The place in the source nearest to a point, which is from the block's top left.
    pub fn source_near(&self, point: Pos2) -> usize {
        if self.galley.rows.is_empty() {
            return self.source_at(0);
        }
        let cursor = self.galley.cursor_from_pos(point.to_vec2() - self.text_pos);
        self.source_at(cursor.index.into())
    }

    /// The place on the row above or below the one the source place is on, at about this x (from the block's left);
    /// None when it's already on the first or last row.
    pub fn source_on_row(&self, source: usize, x: f32, down: bool) -> Option<usize> {
        let display = self.display_at(source);
        let row = self.row_of(display);
        let target = if down { row + 1 } else { row.checked_sub(1)? };
        let placed = self.galley.rows.get(target)?;
        let starts = self.row_starts();
        let column: usize = placed.row.char_at(x - self.text_pos.x - placed.pos.x).into();
        let column = column.min(usize::from(placed.row.char_count_excluding_newline()));
        Some(self.source_at(starts[target] + column))
    }

    /// The place at the first or last row at about this x.
    pub fn source_on_edge_row(&self, x: f32, last: bool) -> usize {
        let Some(placed) = (if last { self.galley.rows.last() } else { self.galley.rows.first() }) else {
            return self.source_at(0);
        };
        let starts = self.row_starts();
        let target = if last { self.galley.rows.len() - 1 } else { 0 };
        let column: usize = placed.row.char_at(x - self.text_pos.x - placed.pos.x).into();
        let column = column.min(usize::from(placed.row.char_count_excluding_newline()));
        self.source_at(starts[target] + column)
    }

    /// The start or end of the row a place is on.
    pub fn row_edge(&self, source: usize, end: bool) -> usize {
        let display = self.display_at(source);
        let row = self.row_of(display);
        let Some(placed) = self.galley.rows.get(row) else {
            return source;
        };
        let start = self.row_starts()[row];
        let at = if end { start + usize::from(placed.row.char_count_excluding_newline()) } else { start };
        // The start is the near side of any markup there.
        if end { self.source_at(at) } else { self.near_source_at(at) }
    }

    /// Like `source_at`, but on the near side of hidden markup.
    fn near_source_at(&self, display: usize) -> usize {
        match self.pieces.iter().find(|p| p.disp.0 <= display && display <= p.disp.1) {
            Some(piece) if piece.linear => piece.src.0 + (display - piece.disp.0),
            Some(piece) => piece.src.0,
            None => 0,
        }
    }

    /// Where the pointer, from the block's top left, is over a run that's a link or a tick box.
    pub fn run_near(&self, point: Pos2) -> Option<usize> {
        if self.galley.rows.is_empty() {
            return None;
        }
        let local = point.to_vec2() - self.text_pos;
        let rect = Rect::from_min_size(Pos2::ZERO, self.galley.size());
        if !rect.expand(2.0).contains(local.to_pos2()) {
            return None;
        }
        let cursor = self.galley.cursor_from_pos(local);
        let index: usize = cursor.index.into();
        // The character the point is over: the one to the right of the cursor, unless it's past the end of its row.
        self.run_at_display(index).or_else(|| index.checked_sub(1).and_then(|before| self.run_at_display(before)))
    }
}

/// Paints a block: its quote bars, box, marker, selection, text and caret. `selection` and `caret` are in the block's source.
pub fn paint(laid: &Laid, block: &RichBlock, painter: &egui::Painter, origin: Pos2, selection: Option<(usize, usize)>, caret: Option<usize>, selection_colour: Color32, caret_colour: Color32) {
    for depth in 0..block.quote {
        let x = origin.x + 4.0 + depth as f32 * QUOTE;
        painter.vline(x, origin.y..=origin.y + laid.bar_height, Stroke::new(2.0, theme::border()));
    }
    if let Some(y) = laid.heading_rule {
        let left = block.indent as f32 * INDENT + block.quote as f32 * QUOTE;
        painter.hline(origin.x + left..=origin.x + laid.width, origin.y + y, Stroke::new(1.0, theme::border()));
    }
    if let Some(boxed) = laid.boxed {
        painter.rect_filled(boxed.translate(origin.to_vec2()), 0.0, theme::ruler_back());
    }
    if let Some((galley, at)) = &laid.marker {
        painter.galley(origin + at.to_vec2(), galley.clone(), theme::text_dim());
    }
    let text_origin = origin + laid.text_pos;
    if let Some((from, to)) = selection.filter(|(from, to)| from != to) {
        let (da, db) = (laid.display_at(from.min(to)), laid.display_at(from.max(to)));
        let starts = laid.row_starts();
        for (number, placed) in laid.galley.rows.iter().enumerate() {
            let start = starts[number];
            let end = start + usize::from(placed.row.char_count_excluding_newline());
            if db < start || da > end {
                continue;
            }
            let (first, last) = (da.max(start) - start, db.min(end) - start);
            let left = placed.row.x_offset(first.into());
            let mut right = placed.row.x_offset(last.into());
            // The line break shows as selected too, if the selection goes on past it.
            if db > end && placed.ends_with_newline {
                right += placed.row.height() * 0.4;
            }
            if right > left {
                let top = text_origin + Vec2::new(placed.pos.x, placed.pos.y);
                painter.rect_filled(Rect::from_min_max(top + Vec2::new(left, 0.0), top + Vec2::new(right, placed.row.height())), 0.0, selection_colour);
            }
        }
    }
    if !laid.galley.rows.is_empty() {
        painter.galley(text_origin, laid.galley.clone(), theme::text());
    }
    for (at, formula) in &laid.formulas {
        if let Some(base) = laid.glyph_baseline(*at) {
            crate::maths_view::paint(painter, formula, text_origin + Vec2::new(base.x, base.y - formula.baseline), theme::text());
        }
    }
    if let Some(at) = caret {
        let rect = laid.caret_rect(at).translate(origin.to_vec2());
        painter.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x - 0.75, rect.min.y), Pos2::new(rect.min.x + 0.75, rect.max.y)), 0.0, caret_colour);
    }
}

/// The blocks of a document with how tall each is. Heights not yet known are estimated; the real ones are put in as
/// blocks are laid out, and kept for blocks that read the same when the document changes.
pub struct Page {
    pub blocks: Vec<RichBlock>,
    heights: Vec<f32>,
    exact: Vec<bool>,
    remembered: HashMap<u64, (u32, f32)>,
    width: f32,
}

impl Page {
    pub fn new(blocks: Vec<RichBlock>, old: Option<&Page>, width: f32) -> Self {
        let remembered = old.map(|old| old.remembered.clone()).unwrap_or_default();
        let mut page = Self { heights: Vec::new(), exact: Vec::new(), blocks, remembered, width };
        page.heights = vec![0.0; page.blocks.len()];
        page.exact = vec![false; page.blocks.len()];
        page.reset_heights();
        page
    }

    fn reset_heights(&mut self) {
        let bits = self.width.to_bits();
        for (number, block) in self.blocks.iter().enumerate() {
            match self.remembered.get(&block.id) {
                Some((at, height)) if *at == bits => {
                    self.heights[number] = *height;
                    self.exact[number] = true;
                }
                _ => {
                    self.heights[number] = estimate(block, self.width);
                    self.exact[number] = false;
                }
            }
        }
        if self.remembered.len() > 40_000 {
            self.remembered.clear();
        }
    }

    /// A new width means every height is to be found again.
    pub fn set_width(&mut self, width: f32) {
        if (self.width - width).abs() > 0.5 {
            self.width = width;
            self.remembered.clear();
            self.reset_heights();
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self, number: usize) -> f32 {
        self.heights.get(number).copied().unwrap_or(0.0)
    }

    #[cfg(test)]
    pub fn is_exact(&self, number: usize) -> bool {
        self.exact.get(number).copied().unwrap_or(false)
    }

    /// Notes how tall a block turned out to be. `at_rest` says it was laid out with nothing touching it, so the height
    /// will be the same next time.
    pub fn set_height(&mut self, number: usize, height: f32, at_rest: bool) {
        if let Some(slot) = self.heights.get_mut(number) {
            *slot = height;
            self.exact[number] = true;
            if at_rest {
                self.remembered.insert(self.blocks[number].id, (self.width.to_bits(), height));
            }
        }
    }

    /// The top of each block, and the bottom of the last.
    pub fn tops(&self) -> Vec<f32> {
        let mut tops = Vec::with_capacity(self.blocks.len() + 1);
        let mut y = 0.0;
        for height in &self.heights {
            tops.push(y);
            y += height;
        }
        tops.push(y);
        tops
    }
}

/// The block that has a vertical place, given each block's top as `Page::tops` has them.
pub fn block_at(tops: &[f32], y: f32) -> usize {
    let blocks = tops.len().saturating_sub(1);
    if blocks == 0 {
        return 0;
    }
    let after = tops[..blocks].partition_point(|top| *top <= y);
    after.saturating_sub(1).min(blocks - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(start: usize, text: &str) -> Run {
        Run::new(start, text, Look::default())
    }

    /// `**bold**` between two plain words, the marks hidden until the caret is near.
    fn sample() -> RichBlock {
        let mut open = run(2, "**");
        open.conceal = Some(Conceal { zone: (2, 10), instead: String::new() });
        open.mark = true;
        open.atomic = true;
        let mut bold = run(4, "bold");
        bold.look.strong = true;
        let mut close = run(8, "**");
        close.conceal = Some(Conceal { zone: (2, 10), instead: String::new() });
        close.mark = true;
        close.atomic = true;
        RichBlock::new(BlockKind::Text { heading: 0 }, 0, 0, vec![run(0, "a "), open, bold, close, run(10, " z")]).seal()
    }

    fn laid(block: &RichBlock, touched: Option<(usize, usize)>) -> Laid {
        let ctx = egui::Context::default();
        let mut result = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {
            result = Some(layout(&ctx, block, touched, 300.0, 0.0));
        });
        result.unwrap()
    }

    #[test]
    fn hidden_markup_has_no_width_and_the_map_steps_over_it() {
        let block = sample();
        let at_rest = laid(&block, None);
        assert_eq!(at_rest.display_len, "a bold z".len());
        // Source places either side of the marks are the same place on the screen.
        assert_eq!(at_rest.display_at(2), 2);
        assert_eq!(at_rest.display_at(3), 2, "inside hidden marks, where they are");
        assert_eq!(at_rest.display_at(4), 2);
        assert_eq!(at_rest.display_at(8), 6);
        assert_eq!(at_rest.display_at(10), 6);
        // The other way: the far side of the marks.
        assert_eq!(at_rest.source_at(2), 4);
        assert_eq!(at_rest.source_at(6), 10);
        assert_eq!(at_rest.source_at(0), 0);
        // With the caret against them they show, and the map is one to one.
        let near = laid(&block, Some((2, 2)));
        assert_eq!(near.display_len, "a **bold** z".len());
        for place in 0..=12 {
            assert_eq!(near.source_at(near.display_at(place)), place);
        }
    }

    #[test]
    fn the_caret_never_stops_inside_marks_it_steps_over() {
        let block = sample();
        assert_eq!(block.step_over(3, true), 4);
        assert_eq!(block.step_over(3, false), 2);
        assert_eq!(block.step_over(9, true), 10);
        assert_eq!(block.step_over(5, true), 5, "inside the word it's free");
        for place in 0..=12 {
            let at_rest = laid(&block, None);
            let landed = at_rest.source_at(at_rest.display_at(place));
            assert!(landed != 3 && landed != 9, "{place} landed inside a mark at {landed}");
        }
    }

    #[test]
    fn tabs_and_stand_ins_are_atomic() {
        let mut tab = run(1, "\t");
        tab.replace = Some("    ".to_string());
        let block = RichBlock::new(BlockKind::Raw, 0, 0, vec![run(0, "a"), tab, run(2, "b")]).seal();
        let laid = laid(&block, None);
        assert_eq!(laid.display_len, 6);
        assert_eq!(laid.display_at(1), 1);
        assert_eq!(laid.display_at(2), 5);
        assert_eq!(laid.source_at(1), 1);
        assert_eq!(laid.source_at(5), 2);
        assert_eq!(laid.source_at(3), 1, "the nearer edge");
        assert_eq!(laid.source_at(4), 2);
    }

    #[test]
    fn wrapped_text_moves_by_rows_and_keeps_its_column() {
        let words = "word ".repeat(40);
        let block = RichBlock::new(BlockKind::Text { heading: 0 }, 0, 0, vec![run(0, words.trim_end())]).seal();
        let ctx = egui::Context::default();
        let mut result = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {
            result = Some(layout(&ctx, &block, None, 200.0, 0.0));
        });
        let laid = result.unwrap();
        assert!(laid.row_count() > 3, "{} rows", laid.row_count());
        let start = laid.row_edge(82, false);
        let end = laid.row_edge(82, true);
        assert!(start < 82 && end >= 82 && end - start < 40, "{start} {end}");
        let x = laid.caret_rect(82).min.x;
        let down = laid.source_on_row(82, x, true).unwrap();
        let back = laid.source_on_row(down, x, false).unwrap();
        assert!(down > end - 5, "down is on the next row ({down} after {end})");
        assert!((laid.caret_rect(down).min.x - x).abs() < 12.0, "same column, within a character");
        assert_eq!(laid.row_at(back), laid.row_at(82));
        assert!(laid.source_on_row(0, 0.0, false).is_none(), "the first row has none above it");
        let last = laid.source_on_edge_row(0.0, true);
        assert_eq!(laid.row_at(last), laid.row_count() - 1);
    }

    #[test]
    fn blocks_that_read_the_same_share_a_height() {
        let a = sample();
        let b = sample();
        assert_eq!(a.id, b.id);
        let mut page = Page::new(vec![a], None, 400.0);
        page.set_height(0, 33.0, true);
        let next = Page::new(vec![b], Some(&page), 400.0);
        assert_eq!(next.height(0), 33.0);
        assert!(next.is_exact(0));
        let mut resized = Page::new(vec![sample()], Some(&page), 400.0);
        resized.set_width(300.0);
        assert!(!resized.is_exact(0), "a new width means finding it again");
    }

    #[test]
    fn the_block_at_a_height_is_found_by_the_tops() {
        let tops = [0.0, 10.0, 10.0, 30.0, 50.0];
        assert_eq!(block_at(&tops, 0.0), 0);
        assert_eq!(block_at(&tops, 9.9), 0);
        assert_eq!(block_at(&tops, 10.0), 2, "a block with no height is passed over");
        assert_eq!(block_at(&tops, 49.0), 3);
        assert_eq!(block_at(&tops, 500.0), 3);
        assert_eq!(block_at(&[0.0], 5.0), 0);
    }
}

//! Where everything is on the tracker's new screen, in logical pixels (the window scales them up by a whole number).
//! One `Geometry` is worked out from the tab's own size, the song's channel count and what the person has chosen
//! (the sample panel, the density, the bank size), and it is the only place channel edges come from: the scopes, the
//! headers, the beat stripes, the editing strip, the cursor, a block, the mouse and the borders all use
//! `edges`, so a channel's scope, header and column share their left and right edges to the pixel.
//! Pure sums, so the screen's hits can be tested without drawing.

use super::doc::Caps;
use super::ops::Field;
use super::view::{Btn, Fld, R};

/// What the outside edges take in all (half each side), and the fixed row-number gutter's usual and narrow widths.
pub const OUTER: i32 = 8;
pub const GUTTER: i32 = 32;
pub const GUTTER_NARROW: i32 = 24;
pub const ROW_PITCH: i32 = 10;
pub const STRIP_H: i32 = 22;
pub const SPLIT_W: i32 = 4;
pub const PANEL_MIN: i32 = 152;
pub const PANEL_TYPICAL: i32 = 208;
pub const PANEL_MAX: i32 = 360;
/// Heights of the bands.
pub const STATUS_H: i32 = 12;
pub const HEADER_H: i32 = 12;
pub const CHSTRIP_H: i32 = 13;
pub const FOOTER_H: i32 = 11;
pub const LINE_H: i32 = 13;
/// The least rows either side of the strip the layout tries to keep before it folds the deck or shrinks the scopes.
pub const WANTED_ROWS: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Studio,
    Standard,
    Compact,
    /// The 6 by 8 font, opt-in.
    Condensed,
}

impl Density {
    pub const ALL: [Density; 4] = [Density::Studio, Density::Standard, Density::Compact, Density::Condensed];

    /// How wide a glyph's cell is.
    pub fn glyph_w(self) -> i32 {
        if self == Density::Condensed { 6 } else { 8 }
    }

    /// The gap between the note, sample, volume and effect groups.
    pub fn gap(self) -> i32 {
        match self {
            Density::Studio | Density::Standard => 8,
            _ => 3,
        }
    }

    /// What a channel takes beyond its data: padding and the separator.
    pub fn pad(self) -> i32 {
        match self {
            Density::Studio => 32,
            Density::Standard => 12,
            _ => 6,
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Density::Studio => "STU",
            Density::Standard => "STD",
            Density::Compact => "CMP",
            Density::Condensed => "CON",
        }
    }
}

/// The glyphs a step holds and the groups they fall in: note 3, sample 2, (volume 2 on the PC), effect 3.
fn cell_of(caps: &Caps) -> (i32, i32) {
    if caps.volume_column { (10, 4) } else { (8, 3) }
}

/// The width of a step's data at a density: its glyphs and the gaps between its groups.
pub fn data_width(caps: &Caps, d: Density) -> i32 {
    let (glyphs, groups) = cell_of(caps);
    glyphs * d.glyph_w() + (groups - 1) * d.gap()
}

/// The narrowest a channel can be at a density, measured from the real fields (a volume column widens it).
pub fn min_channel_width(caps: &Caps, d: Density) -> i32 {
    data_width(caps, d) + d.pad()
}

/// Where a field's first glyph is from the start of a step's data, and its width, at a density.
pub fn field_span(caps: &Caps, d: Density, field: Field) -> (i32, i32) {
    let (gw, gap) = (d.glyph_w(), d.gap());
    let sample = 3 * gw + gap;
    let (volume, effect) = if caps.volume_column { (sample + 2 * gw + gap, sample + 2 * gw + gap + 2 * gw + gap) } else { (0, sample + 2 * gw + gap) };
    match field {
        Field::Note => (0, 3 * gw),
        Field::SampleHigh => (sample, gw),
        Field::SampleLow => (sample + gw, gw),
        Field::VolumeHigh => (volume, gw),
        Field::VolumeLow => (volume + gw, gw),
        Field::Effect => (effect, gw),
        Field::ParamHigh => (effect + gw, gw),
        Field::ParamLow => (effect + 2 * gw, gw),
    }
}

pub fn fields_of(caps: &Caps) -> Vec<Field> {
    [Field::Note, Field::SampleHigh, Field::SampleLow, Field::VolumeHigh, Field::VolumeLow, Field::Effect, Field::ParamHigh, Field::ParamLow].into_iter().filter(|f| caps.volume_column || !matches!(f, Field::VolumeHigh | Field::VolumeLow)).collect()
}

/// Which of the three kinds of song a count of channels belongs to, for remembering the panel, density and bank size:
/// four, eight, or sixteen and more.
pub fn class_of(channels: usize) -> usize {
    if channels <= 4 {
        0
    } else if channels <= 8 {
        1
    } else {
        2
    }
}

/// What is remembered for one kind of song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassPrefs {
    pub panel_open: bool,
    /// 0 is automatic.
    pub panel_w: i32,
    /// The person dragged the splitter or toggled the panel: it is not shrunk or closed to fit more channels.
    pub panel_user: bool,
    /// None lets the layout choose.
    pub density: Option<Density>,
    /// 0 lets the layout choose.
    pub bank: usize,
}

impl Default for ClassPrefs {
    fn default() -> ClassPrefs {
        ClassPrefs { panel_open: true, panel_w: 0, panel_user: false, density: None, bank: 0 }
    }
}

/// Everything a layout is worked out from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub width: i32,
    pub height: i32,
    pub caps: Caps,
    pub prefs: ClassPrefs,
    pub first: usize,
    pub pattern_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckMode {
    /// The groups: song, sample, transport, timing and operations.
    Full,
    /// The same controls in a flow of one or two lines.
    Compact,
    /// A single thin transport strip.
    Thin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    Song,
    Sample,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Group(&'static str),
    Label(&'static str),
    Value(Fld),
    Left(Fld),
    Right(Fld),
    Button(Btn),
    Name(Name),
}

/// A control of the deck: where it is and what it is, for painting and for the mouse alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub r: R,
    pub kind: Kind,
}

const FIELD_PITCH: i32 = 11;
const ARROW_W: i32 = 10;

fn value_chars(fld: Fld) -> i32 {
    match fld {
        Fld::Pos | Fld::Pattern | Fld::Length | Fld::Tempo => 3,
        Fld::Finetune => 4,
        Fld::Sample | Fld::Volume | Fld::Speed | Fld::Step => 2,
        Fld::Octave => 1,
        Fld::SampleLength | Fld::Repeat | Fld::RepLen => 6,
    }
}

fn label_of(fld: Fld) -> &'static str {
    match fld {
        Fld::Pos => "POS",
        Fld::Pattern => "PATTERN",
        Fld::Length => "LENGTH",
        Fld::Finetune => "FINETUNE",
        Fld::Sample => "SAMPLE",
        Fld::Volume => "VOLUME",
        Fld::SampleLength => "LENGTH",
        Fld::Repeat => "REPEAT",
        Fld::RepLen => "REPLEN",
        Fld::Tempo => "TEMPO",
        Fld::Speed => "SPEED",
        Fld::Octave => "OCT",
        Fld::Step => "STEP",
    }
}

/// A field's label, value and arrows at a place, the label `label_w` wide (in 6 by 8 letters).
fn push_field(items: &mut Vec<Item>, x: i32, y: i32, fld: Fld, label_w: i32, arrows: bool) -> i32 {
    let value_w = value_chars(fld) * 8 + 4;
    items.push(Item { r: R::new(x, y, label_w, 10), kind: Kind::Label(label_of(fld)) });
    items.push(Item { r: R::new(x + label_w, y, value_w, 10), kind: Kind::Value(fld) });
    if arrows {
        items.push(Item { r: R::new(x + label_w + value_w + 2, y, ARROW_W, 10), kind: Kind::Left(fld) });
        items.push(Item { r: R::new(x + label_w + value_w + 2 + ARROW_W + 1, y, ARROW_W, 10), kind: Kind::Right(fld) });
    }
    label_w + value_w + 2 + ARROW_W * 2 + 1
}

fn label_width(fld: Fld) -> i32 {
    label_of(fld).len() as i32 * 6 + 2
}

fn button_label(btn: Btn) -> &'static str {
    super::view::BUTTONS.iter().find(|b| b.0 == btn).map_or("", |b| b.1)
}

/// The full deck's width; narrower tabs fold it.
pub const FULL_DECK_W: i32 = 584;
const FULL_DECK_H: i32 = 60;

/// The deck's controls laid out for a mode in a width, and the height they take.
pub fn deck_layout(mode: DeckMode, width: i32) -> (Vec<Item>, i32) {
    let mut items = Vec::new();
    match mode {
        DeckMode::Full => {
            let (top, mut x) = (3, 4);
            // Song.
            let song_w = label_width(Fld::Pattern) + value_chars(Fld::Pattern) * 8 + 4 + 2 + ARROW_W * 2 + 1;
            items.push(Item { r: R::new(x, top, song_w, 9), kind: Kind::Group("SONG") });
            for (i, fld) in [Fld::Pos, Fld::Pattern, Fld::Length].into_iter().enumerate() {
                push_field(&mut items, x, top + 10 + i as i32 * FIELD_PITCH, fld, label_width(Fld::Pattern), true);
            }
            items.push(Item { r: R::new(x, top + 10 + 3 * FIELD_PITCH, song_w, 10), kind: Kind::Name(Name::Song) });
            x += song_w + 6;
            // Sample: two columns of fields and the name across both.
            let col1 = label_width(Fld::Finetune) + value_chars(Fld::Finetune) * 8 + 4 + 2 + ARROW_W * 2 + 1;
            let col2 = label_width(Fld::Repeat) + value_chars(Fld::Repeat) * 8 + 4 + 2 + ARROW_W * 2 + 1;
            let sample_w = col1 + 4 + col2;
            items.push(Item { r: R::new(x, top, sample_w, 9), kind: Kind::Group("SAMPLE") });
            for (i, fld) in [Fld::Sample, Fld::Volume, Fld::Finetune].into_iter().enumerate() {
                push_field(&mut items, x, top + 10 + i as i32 * FIELD_PITCH, fld, label_width(Fld::Finetune), true);
            }
            for (i, fld) in [Fld::SampleLength, Fld::Repeat, Fld::RepLen].into_iter().enumerate() {
                push_field(&mut items, x + col1 + 4, top + 10 + i as i32 * FIELD_PITCH, fld, label_width(Fld::Repeat), fld != Fld::SampleLength);
            }
            items.push(Item { r: R::new(x, top + 10 + 3 * FIELD_PITCH, sample_w, 10), kind: Kind::Name(Name::Sample) });
            x += sample_w + 6;
            // Timing.
            let timing_w = label_width(Fld::Tempo) + value_chars(Fld::Tempo) * 8 + 4 + 2 + ARROW_W * 2 + 1;
            items.push(Item { r: R::new(x, top, timing_w, 9), kind: Kind::Group("TIMING") });
            for (i, fld) in [Fld::Tempo, Fld::Speed, Fld::Octave, Fld::Step].into_iter().enumerate() {
                push_field(&mut items, x, top + 10 + i as i32 * FIELD_PITCH, fld, label_width(Fld::Tempo), true);
            }
            x += timing_w + 6;
            // Transport: two rows of three tall buttons, and the operations under them.
            let bw = 50;
            items.push(Item { r: R::new(x, top, bw * 3 + 4, 9), kind: Kind::Group("TRANSPORT") });
            for (i, btn) in [Btn::Play, Btn::PlayPattern, Btn::Edit, Btn::Record, Btn::Stop, Btn::Clear].into_iter().enumerate() {
                items.push(Item { r: R::new(x + (i as i32 % 3) * (bw + 2), top + 10 + (i as i32 / 3) * 16, bw, 15), kind: Kind::Button(btn) });
            }
            for (i, btn) in [Btn::EditOp, Btn::DiskOp, Btn::Sampler].into_iter().enumerate() {
                items.push(Item { r: R::new(x + i as i32 * (bw + 2), top + 10 + 32, bw, 11), kind: Kind::Button(btn) });
            }
            (items, FULL_DECK_H)
        }
        DeckMode::Compact | DeckMode::Thin => {
            let thin = mode == DeckMode::Thin;
            // In the order of what to keep.
            let mut flow: Vec<Vec<Item>> = Vec::new();
            let button = |btn: Btn| {
                let w = button_label(btn).len() as i32 * 6 + 8;
                vec![Item { r: R::new(0, 0, w, 11), kind: Kind::Button(btn) }]
            };
            let field = |fld: Fld, arrows: bool| {
                let mut v = Vec::new();
                push_field(&mut v, 0, 0, fld, label_width(fld), arrows);
                v
            };
            for btn in [Btn::Play, Btn::PlayPattern, Btn::Stop, Btn::Record, Btn::Edit] {
                flow.push(button(btn));
            }
            if !thin {
                for fld in [Fld::Tempo, Fld::Speed, Fld::Octave, Fld::Step] {
                    flow.push(field(fld, true));
                }
                for btn in [Btn::DiskOp, Btn::EditOp, Btn::Sampler] {
                    flow.push(button(btn));
                }
                for fld in [Fld::Sample, Fld::Volume, Fld::Pos, Fld::Pattern] {
                    flow.push(field(fld, true));
                }
            }
            let max_lines = if thin { 1 } else { 2 };
            let (mut x, mut line) = (4, 0);
            for group in flow {
                let w = group.iter().map(|i| i.r.x + i.r.w).max().unwrap_or(0);
                if x + w > width - 4 {
                    if line + 1 >= max_lines {
                        continue;
                    }
                    line += 1;
                    x = 4;
                }
                for mut i in group {
                    i.r = R::new(i.r.x + x, i.r.y + 2 + line * LINE_H, i.r.w, i.r.h);
                    items.push(i);
                }
                x += w + 5;
            }
            let lines = items.iter().map(|i| (i.r.y - 2) / LINE_H).max().unwrap_or(0) + 1;
            (items, lines * LINE_H + 3)
        }
    }
}

/// What a click in the pattern is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatHit {
    /// Rows from the editing strip.
    pub offset: i32,
    /// The index among the visible channels, and the song channel.
    pub slot: usize,
    pub channel: usize,
    pub field: Field,
}

#[derive(Clone, Debug)]
pub struct Geometry {
    pub input: Input,
    pub caps: Caps,
    pub density: Density,
    pub gutter: i32,
    pub first: usize,
    pub count: usize,
    /// The edges of the visible channels, `count + 1` of them, in x.
    pub edges: Vec<i32>,
    /// The channels' right edge (the left is `edges[0]`).
    pub right: i32,
    pub panel: Option<R>,
    pub splitter: Option<R>,
    /// The panel is closed, to be opened from its tab.
    pub drawer: bool,
    #[allow(dead_code)]
    pub deck_mode: DeckMode,
    pub deck: R,
    pub deck_items: Vec<Item>,
    pub scopes: R,
    pub status: R,
    pub chstrip: R,
    pub headers: R,
    pub edit: R,
    pub footer: R,
    pub rows_each: i32,
    pub strip: R,
}

impl Geometry {
    /// Lays the screen out for a tab of `width` by `height` logical pixels.
    pub fn new(input: Input) -> Geometry {
        let caps = input.caps;
        let n = caps.channels.max(1);
        let width = input.width.max(120);
        let height = input.height.max(60);
        let (count, panel_w, density, gutter) = solve(&Input { width, ..input }, n);
        let first = input.first.min(n - count);
        let main_right = width - OUTER / 2 - panel_w;
        let left = OUTER / 2 + gutter;
        let avail = (main_right - left).max(count as i32);
        let edges: Vec<i32> = (0..=count).map(|i| left + (i as i32 * avail) / count as i32).collect();
        let drawer = panel_w == 0;
        // The bands, top to bottom, folded as the height asks.
        let hidden = count < n;
        let chstrip_h = if hidden { CHSTRIP_H } else { 0 };
        let main_w = if panel_w > 0 { main_right } else { width };
        let fixed = |footer: i32| STATUS_H + chstrip_h + HEADER_H + footer;
        let want = WANTED_ROWS * 2 * ROW_PITCH + STRIP_H;
        let scope_target = (height * 11 / 100).clamp(24, 48);
        let (deck_full, deck_compact) = (deck_layout(DeckMode::Full, width), deck_layout(DeckMode::Compact, width));
        let thin = deck_layout(DeckMode::Thin, main_w);
        let mut choice = None;
        if !input.pattern_only {
            let candidates = [(DeckMode::Full, scope_target), (DeckMode::Compact, scope_target), (DeckMode::Compact, 24), (DeckMode::Compact, 16), (DeckMode::Compact, 0)];
            for (mode, scopes) in candidates {
                let deck_h = match mode {
                    DeckMode::Full if width >= FULL_DECK_W => deck_full.1,
                    DeckMode::Full => continue,
                    _ => deck_compact.1,
                };
                let edit_h = height - deck_h - scopes - fixed(FOOTER_H);
                if edit_h >= want {
                    choice = Some((mode, scopes));
                    break;
                }
            }
            if choice.is_none() {
                let edit_h = height - deck_compact.1 - fixed(FOOTER_H);
                if edit_h >= 3 * ROW_PITCH * 2 + STRIP_H {
                    choice = Some((DeckMode::Compact, 0));
                }
            }
        }
        let (deck_mode, scope_h, footer_h) = match choice {
            Some((m, s)) => (m, s, FOOTER_H),
            None => (DeckMode::Thin, 0, 0),
        };
        let (deck_items, deck_h) = match deck_mode {
            DeckMode::Full => deck_full,
            DeckMode::Compact => deck_compact,
            DeckMode::Thin => thin,
        };
        let status_h = if deck_mode == DeckMode::Thin { 0 } else { STATUS_H };
        let mut y = 0;
        let deck = R::new(0, y, width, deck_h);
        y += deck_h;
        let scopes = R::new(0, y, main_w, scope_h);
        y += scope_h;
        let status = R::new(0, y, main_w, status_h);
        y += status_h;
        let chstrip = R::new(0, y, main_w, chstrip_h);
        y += chstrip_h;
        let headers = R::new(0, y, main_w, HEADER_H);
        y += HEADER_H;
        let edit_h = (height - y - footer_h).max(STRIP_H);
        let edit = R::new(0, y, main_w, edit_h);
        let footer = R::new(0, y + edit_h, main_w, footer_h);
        let rows_each = ((edit_h - STRIP_H) / (2 * ROW_PITCH)).max(0);
        let spare = edit_h - STRIP_H - rows_each * 2 * ROW_PITCH;
        let strip_y = y + spare / 2 + rows_each * ROW_PITCH;
        let strip = R::new(OUTER / 2, strip_y, main_right - OUTER / 2, STRIP_H);
        let panel = (panel_w > 0).then(|| R::new(main_right, deck_h, panel_w, height - deck_h));
        let splitter = panel.map(|p| R::new(p.x, p.y, SPLIT_W, p.h));
        Geometry { input, caps, density, gutter, first, count, edges, right: main_right, panel, splitter, drawer, deck_mode, deck, deck_items, scopes, status, chstrip, headers, edit, footer, rows_each, strip }
    }

    pub fn width(&self) -> i32 {
        self.input.width.max(120)
    }

    pub fn height(&self) -> i32 {
        self.input.height.max(60)
    }

    pub fn channels(&self) -> usize {
        self.caps.channels
    }

    pub fn visible(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.count
    }

    pub fn hidden_any(&self) -> bool {
        self.count < self.caps.channels
    }

    /// A visible channel's left edge and width.
    pub fn column(&self, slot: usize) -> (i32, i32) {
        (self.edges[slot], self.edges[slot + 1] - self.edges[slot])
    }

    pub fn slot_of(&self, channel: usize) -> Option<usize> {
        self.visible().contains(&channel).then(|| channel - self.first)
    }

    /// The width of a step's data at this density, and its place in a column: centred, on whole pixels.
    pub fn data_x(&self, slot: usize) -> i32 {
        let (x, w) = self.column(slot);
        x + (w - data_width(&self.caps, self.density)) / 2
    }

    pub fn field_x(&self, slot: usize, field: Field) -> i32 {
        self.data_x(slot) + field_span(&self.caps, self.density, field).0
    }

    pub fn field_w(&self, field: Field) -> i32 {
        field_span(&self.caps, self.density, field).1
    }

    /// From the first field's left to the last field's right: what a block tints.
    pub fn step_extent(&self, slot: usize) -> (i32, i32) {
        (self.data_x(slot), data_width(&self.caps, self.density))
    }

    /// The editing area's rows: offset 0 is the strip.
    pub fn row_rect(&self, offset: i32) -> R {
        let (x, w) = (self.strip.x, self.strip.w);
        match offset {
            0 => self.strip,
            o if o < 0 => R::new(x, self.strip.y + o * ROW_PITCH, w, ROW_PITCH),
            o => R::new(x, self.strip.y + STRIP_H + (o - 1) * ROW_PITCH, w, ROW_PITCH),
        }
    }

    /// How many rows from the strip a y is, when it is in a row.
    pub fn offset_at(&self, y: i32) -> Option<i32> {
        let s = self.strip.y;
        if y >= s && y < s + STRIP_H {
            Some(0)
        } else if y < s && y >= s - self.rows_each * ROW_PITCH {
            Some(-((s - y + ROW_PITCH - 1) / ROW_PITCH))
        } else if y >= s + STRIP_H && y < s + STRIP_H + self.rows_each * ROW_PITCH {
            Some(1 + (y - s - STRIP_H) / ROW_PITCH)
        } else {
            None
        }
    }

    /// The field a distance into a step's data is on: the gaps between fields go to the nearer one.
    pub fn field_at(&self, rel: i32) -> Field {
        let fields = fields_of(&self.caps);
        for pair in fields.windows(2) {
            let (a, b) = (field_span(&self.caps, self.density, pair[0]), field_span(&self.caps, self.density, pair[1]));
            if rel < (a.0 + a.1 + b.0 + 1) / 2 {
                return pair[0];
            }
        }
        *fields.last().expect("a step has fields")
    }

    /// What a point in the rows is.
    pub fn hit(&self, x: i32, y: i32) -> Option<PatHit> {
        let offset = self.offset_at(y)?;
        if x < self.edges[0] || x >= self.right {
            return None;
        }
        let slot = (0..self.count).find(|&i| x < self.edges[i + 1])?;
        let field = self.field_at(x - self.data_x(slot));
        Some(PatHit { offset, slot, channel: self.first + slot, field })
    }

    /// The channel and the field the row-number gutter or a padding edge is nearest, clamped to the columns.
    pub fn hit_clamped(&self, x: i32, y: i32) -> Option<PatHit> {
        let x = x.clamp(self.edges[0], self.right - 1);
        self.hit(x, y)
    }

    /// Moves the view just far enough, by a bank at a time, for a channel to show. Never wraps.
    pub fn follow(&mut self, channel: usize) {
        if self.count >= self.caps.channels || self.visible().contains(&channel) {
            return;
        }
        self.first = (channel / self.count * self.count).min(self.caps.channels - self.count);
        if !self.visible().contains(&channel) {
            self.first = channel.min(self.caps.channels - self.count);
        }
    }

    /// The first channel of the bank a step away (or the one-channel pan with `pan`), kept in range.
    pub fn bank_first(&self, direction: i32, pan: bool) -> usize {
        let by = if pan { 1 } else { self.count as i32 };
        (self.first as i32 + direction * by).clamp(0, (self.caps.channels - self.count) as i32) as usize
    }

    /// The band with the numbered activity meters, when channels are hidden: the arrows then one cell for each channel.
    pub fn chstrip_cells(&self) -> R {
        let c = self.chstrip;
        R::new(c.x + 2 + 2 * 12 + 2, c.y, (c.w - 4 - 2 * 12 - 2 - 2).max(self.caps.channels as i32), c.h)
    }

    /// The cell of a channel in the activity strip.
    pub fn chstrip_cell(&self, channel: usize) -> R {
        let area = self.chstrip_cells();
        let n = self.caps.channels as i32;
        let (a, b) = (area.x + channel as i32 * area.w / n, area.x + (channel as i32 + 1) * area.w / n);
        R::new(a, area.y, b - a, area.h)
    }

    /// The two bank arrows at the strip's left.
    pub fn bank_arrow(&self, right: bool) -> R {
        R::new(self.chstrip.x + 2 + if right { 12 } else { 0 }, self.chstrip.y + 1, 11, self.chstrip.h - 2)
    }

    /// The tab that opens a closed sample panel, in the status band's right end.
    pub fn drawer_tab(&self) -> Option<R> {
        self.drawer.then(|| R::new(self.width() - 4 - 36, self.status.y + 1, 36, STATUS_H - 2))
    }
}

/// How many channels show, how wide the panel is (0 for closed), the density and the gutter.
fn solve(inp: &Input, n: usize) -> (usize, i32, Density, i32) {
    let width = inp.width;
    let p = inp.prefs;
    let typical = if p.panel_w > 0 { p.panel_w } else { PANEL_TYPICAL };
    let mut panels: Vec<i32> = if !p.panel_open {
        vec![0]
    } else if p.panel_user {
        vec![typical.clamp(PANEL_MIN, PANEL_MAX)]
    } else {
        vec![typical.clamp(PANEL_MIN, PANEL_MAX), PANEL_MIN, 0]
    };
    panels.dedup();
    let densities: Vec<Density> = match p.density {
        Some(d) => vec![d],
        None => vec![Density::Standard, Density::Compact],
    };
    let counts: Vec<usize> = if p.bank > 0 && p.bank < n { vec![p.bank] } else { std::iter::once(n).chain([8usize, 4].into_iter().filter(|&b| b < n)).collect() };
    let room = |gutter: i32, pw: i32| width - OUTER - gutter - pw;
    for &count in &counts {
        for &pw in &panels {
            for &d in &densities {
                for gutter in [GUTTER, GUTTER_NARROW] {
                    if count as i32 * min_channel_width(&inp.caps, d) <= room(gutter, pw) {
                        // Spare room goes to a wider density, then to the panel.
                        let mut density = d;
                        if p.density.is_none() {
                            density = [Density::Studio, Density::Standard, Density::Compact].into_iter().find(|&u| count as i32 * min_channel_width(&inp.caps, u) <= room(gutter, pw)).unwrap_or(d);
                        }
                        let mut pw = pw;
                        let cap = min_channel_width(&inp.caps, Density::Studio) + 24;
                        if pw > 0 && !p.panel_user {
                            let spare = room(gutter, pw) - count as i32 * cap;
                            if spare > 0 {
                                pw = (pw + spare).min(PANEL_MAX);
                            }
                        }
                        return (count, pw, density, gutter);
                    }
                }
            }
        }
    }
    // Nothing fits at a comfortable density: the condensed font with the panel shut, and as many whole channels as fit.
    let d = p.density.unwrap_or(Density::Condensed);
    let per = min_channel_width(&inp.caps, d);
    let want = if p.bank > 0 { p.bank.min(n) } else { n };
    let fit = ((room(GUTTER_NARROW, 0) / per).max(1) as usize).min(want);
    (fit, 0, d, GUTTER_NARROW)
}

/// The whole-number scale the tab is drawn at, from its size in device pixels: the biggest at which the screen is
/// at least 640 logical pixels wide (800 for a song of more than four channels, which then has room for the sample panel
/// beside eight of them, or 600 when that leaves only one pixel to a pixel), and at least 180 tall.
pub fn auto_scale(dev_w: f32, dev_h: f32, channels: usize) -> i32 {
    let need = if channels <= 4 { 640 } else { 800 };
    let w = dev_w as i32;
    let mut s = (w / need).max(1);
    if s == 1 && w / 2 >= 600 {
        s = 2;
    }
    s = s.min(6);
    while s > 1 && (dev_h as i32) / s < 180 {
        s -= 1;
    }
    s
}

/// The panel width a drag of the splitter to `wanted` ends at: snapped to the nearest width that leaves a whole number
/// of channels at one of the densities, when one is within a few pixels.
pub fn snap_panel(input: &Input, wanted: i32) -> i32 {
    let wanted = wanted.clamp(PANEL_MIN, PANEL_MAX);
    let n = input.caps.channels;
    let mut best: Option<i32> = None;
    for count in 1..=n {
        for d in Density::ALL {
            for gutter in [GUTTER, GUTTER_NARROW] {
                let w = input.width - OUTER - gutter - count as i32 * min_channel_width(&input.caps, d);
                if (PANEL_MIN..=PANEL_MAX).contains(&w) && (w - wanted).abs() <= 8 && best.is_none_or(|b| (w - wanted).abs() < (b - wanted).abs()) {
                    best = Some(w);
                }
            }
        }
    }
    best.unwrap_or(wanted)
}

/// The small buttons at the status band's right end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusBtn {
    Look,
    Scale,
    Density,
    Bank,
    View,
    Panel,
    Midi,
}

impl StatusBtn {
    /// In the order they are given up when there isn't room (the last goes first).
    pub const ORDER: [(StatusBtn, i32); 7] = [(StatusBtn::Panel, 30), (StatusBtn::Look, 30), (StatusBtn::Scale, 30), (StatusBtn::View, 30), (StatusBtn::Density, 30), (StatusBtn::Bank, 36), (StatusBtn::Midi, 36)];
}

/// What the sample panel is made of, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelParts {
    pub head: R,
    pub list: R,
    pub info: R,
    pub wave: R,
}

/// A popup menu: where it goes under the control that opened it, how many columns, and how many to a column.
pub fn menu_layout(anchor: R, items: usize, width: i32, height: i32) -> (R, usize, usize) {
    const COL_W: i32 = 220;
    let y = (anchor.y + anchor.h).min(height - 24);
    let per = (((height - y - 4) / ROW_PITCH).max(1) as usize).min(items.max(1));
    let cols = items.div_ceil(per).max(1);
    let w = (cols as i32 * COL_W + 4).min(width);
    let x = anchor.x.min(width - w).max(0);
    (R::new(x, y, w, per as i32 * ROW_PITCH + 4), cols, per)
}

impl Geometry {
    /// The status band's buttons that fit to the right of what the band says on the left (`left_used` wide).
    pub fn status_buttons(&self, left_used: i32) -> Vec<(R, StatusBtn)> {
        let mut out = Vec::new();
        let mut x = self.status.x + self.status.w - 4;
        for (b, w) in StatusBtn::ORDER {
            if x - w < left_used + 4 {
                break;
            }
            x -= w;
            out.push((R::new(x, self.status.y + 1, w - 2, STATUS_H - 2), b));
        }
        out
    }

    pub fn panel_parts(&self) -> Option<PanelParts> {
        let p = self.panel?;
        let inner = R::new(p.x + SPLIT_W, p.y, p.w - SPLIT_W, p.h);
        let head = R::new(inner.x, inner.y + 1, inner.w, STATUS_H);
        let wave_h = (inner.h * 30 / 100).clamp(36, 96);
        let wave = R::new(inner.x + 1, inner.y + inner.h - 2 - wave_h, inner.w - 2, wave_h);
        let info = R::new(inner.x, wave.y - 11, inner.w, 10);
        let list_y = head.y + head.h + 1;
        let rows = ((info.y - 1 - list_y) / ROW_PITCH).max(1);
        let list = R::new(inner.x + 1, list_y, inner.w - 2, rows * ROW_PITCH);
        Some(PanelParts { head, list, info, wave })
    }
}

impl Geometry {
    /// The mute switch in a header.
    pub fn header_mute(&self, slot: usize) -> R {
        let (x, _) = self.column(slot);
        R::new(x + 2 + 18 + 2, self.headers.y + 1, 10, self.headers.h - 2)
    }

    /// The meter in a header: what is left of the column.
    pub fn header_meter(&self, slot: usize) -> R {
        let (x, w) = self.column(slot);
        let start = x + 2 + 18 + 2 + 10 + 3;
        R::new(start, self.headers.y + 2, (x + w - 3 - start).max(0), self.headers.h - 4)
    }
}

//! Where things are on the tracker's screen, in the screen's own pixels (the window scales them up whole): the
//! panel at the top, the strip of meters and mute switches, and the pattern with its edit row fixed in the middle.
//! Pure sums, so the screen's hits can be tested without drawing.

use super::doc::Caps;
use super::ops::Field;

pub const CHAR_W: i32 = 6;
pub const ROW_H: i32 = 8;
pub const TOP_H: i32 = 116;
pub const STRIP_H: i32 = 14;
pub const NUM_W: i32 = 22;
pub const MIN_W: i32 = 386;
pub const MIN_H: i32 = 212;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleMode {
    /// The biggest whole number of pixels that lets four tracks and the panel show.
    Fill,
    X1,
    X2,
    X3,
}

impl ScaleMode {
    pub const ALL: [ScaleMode; 4] = [ScaleMode::Fill, ScaleMode::X1, ScaleMode::X2, ScaleMode::X3];
}

/// How many window pixels one screen pixel is.
pub fn scale_for(mode: ScaleMode, avail_w: f32, avail_h: f32) -> i32 {
    match mode {
        ScaleMode::X1 => 1,
        ScaleMode::X2 => 2,
        ScaleMode::X3 => 3,
        ScaleMode::Fill => (1..=6).rev().find(|&s| avail_w >= (MIN_W * s) as f32 && avail_h >= (MIN_H * s) as f32).unwrap_or(1),
    }
}

/// The scale "fill" picks for a tab: the biggest whole number that fits the screen's smallest size, but no bigger than
/// leaves 640 screen pixels across (so 1080p gets 3x, 720p 2x, 4K 6x, and the screen never looks chunky), and on a
/// wide tab one step less when that is what lets every track show without scrolling.
pub fn fill_scale(avail_w: f32, avail_h: f32, channels: usize, track_w: i32) -> i32 {
    let fit = scale_for(ScaleMode::Fill, avail_w, avail_h);
    let comfortable = ((avail_w / 640.0) as i32).max(1);
    let mut scale = fit.min(comfortable);
    if channels > 4 {
        let needed = NUM_W + 2 + channels as i32 * track_w;
        let fits = |s: i32| avail_w >= (needed * s) as f32;
        if !fits(scale) {
            // The biggest scale of two or more that shows every track; failing that, two (or what the tab has) with
            // the tracks scrolled: one pixel to a pixel is too small to read (16 tracks on 1080p scroll at 2x).
            scale = (2..scale).rev().find(|&s| fits(s)).unwrap_or(scale.min(2));
        }
    }
    scale
}

/// The narrowest the side panel (the sample list and the wave) can be.
pub const SIDE_MIN: i32 = 132;
pub const SIDE_MAX: i32 = 240;
/// How much wider than its own width a track may grow when the window is wide.
pub const WIDEN_MAX: i32 = 20;

/// The width of one track in the pattern.
pub fn track_width(caps: &Caps) -> i32 {
    (if caps.volume_column { 13 } else { 10 }) * CHAR_W + 10
}

/// Where a field's characters start in a step, and how many: note C-3; sample 01; volume 40 (PC); effect C20.
pub fn field_chars(caps: &Caps, field: Field) -> (i32, i32) {
    let v = i32::from(caps.volume_column);
    match field {
        Field::Note => (0, 3),
        Field::SampleHigh => (4, 1),
        Field::SampleLow => (5, 1),
        Field::VolumeHigh => (7, 1),
        Field::VolumeLow => (8, 1),
        Field::Effect => (7 + 3 * v, 1),
        Field::ParamHigh => (8 + 3 * v, 1),
        Field::ParamLow => (9 + 3 * v, 1),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fld {
    Pos,
    Pattern,
    Length,
    Finetune,
    Sample,
    Volume,
    SampleLength,
    Repeat,
    RepLen,
    Tempo,
    Speed,
    Octave,
    Step,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Play,
    PlayPattern,
    Edit,
    Record,
    Stop,
    Clear,
    EditOp,
    DiskOp,
    Sampler,
}

pub const FIELDS: [(Fld, &str); 9] = [(Fld::Pos, "POS"), (Fld::Pattern, "PATTERN"), (Fld::Length, "LENGTH"), (Fld::Finetune, "FINETUNE"), (Fld::Sample, "SAMPLE"), (Fld::Volume, "VOLUME"), (Fld::SampleLength, "LENGTH"), (Fld::Repeat, "REPEAT"), (Fld::RepLen, "REPLEN")];
pub const BUTTONS: [(Btn, &str); 9] = [(Btn::Play, "PLAY"), (Btn::PlayPattern, "PATTERN"), (Btn::Edit, "EDIT"), (Btn::Record, "RECORD"), (Btn::Stop, "STOP"), (Btn::Clear, "CLEAR"), (Btn::EditOp, "EDIT OP."), (Btn::DiskOp, "DISK OP."), (Btn::Sampler, "SAMPLER")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl R {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> R {
        R { x, y, w, h }
    }

    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// A value box wide enough for seven characters with a pixel of room each side.
pub const VALUE_W: i32 = 7 * CHAR_W + 3;
/// Where the middle of the panel (the buttons) starts.
pub const MID_X: i32 = 56 + VALUE_W + 20;

/// A box that fits `n` characters with a pixel of padding.
pub const fn box_w(n: i32) -> i32 {
    n * CHAR_W + 3
}

/// A field of the left column: its label, its value and its two arrows.
pub fn field_rows(index: usize) -> (R, R, R, R) {
    let y = 2 + index as i32 * 10;
    (R::new(2, y, 54, 9), R::new(56, y, VALUE_W, 9), R::new(56 + VALUE_W + 2, y, 8, 9), R::new(56 + VALUE_W + 11, y, 8, 9))
}

/// The two numbers under the buttons (tempo and speed) and the octave and edit step.
pub fn extra_field(fld: Fld) -> Option<(R, R, R, R)> {
    // (x, y, the label's width, the characters the value holds)
    let (x, y, label, chars) = match fld {
        Fld::Tempo => (MID_X, 72, 32, 3),
        Fld::Speed => (MID_X, 82, 32, 2),
        Fld::Octave => (MID_X, 92, 20, 1),
        Fld::Step => (MID_X + 58, 92, 26, 2),
        _ => return None,
    };
    let value = box_w(chars);
    Some((R::new(x, y, label, 9), R::new(x + label, y, value, 9), R::new(x + label + value + 2, y, 8, 9), R::new(x + label + value + 11, y, 8, 9)))
}

pub fn button_rect(index: usize) -> R {
    R::new(MID_X + (index as i32 % 2) * 56, 2 + (index as i32 / 2) * 14, 54, 12)
}

pub const NAMES_X: i32 = MID_X + 124;
pub const SONG_NAME: R = R::new(NAMES_X, 2, box_w(22), 9);
pub const SAMPLE_NAME: R = R::new(NAMES_X, 13, box_w(22), 9);
pub const SCALE_BUTTON: R = R::new(NAMES_X, 24, 28, 9);
/// Switches to the new look.
pub const LOOK_BUTTON: R = R::new(NAMES_X + 30, 24, 28, 9);
pub const TRACKS_BUTTON: R = R::new(NAMES_X + 60, 24, 75, 9);

/// The status line along the bottom of the panel.
pub const fn status_rect(width: i32) -> R {
    R::new(2, TOP_H - 12, width - 4, 10)
}

/// The area the quadrascopes (or, while the sampler's on, the sample's wave) fill.
pub fn scope_area(width: i32) -> R {
    R::new(NAMES_X, 36, (width - NAMES_X - 4).max(60), TOP_H - 52)
}

/// Where the pattern is drawn and what of it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub track_w: i32,
    /// The first track shown and how many.
    pub first: usize,
    pub visible: usize,
    /// Rows shown (odd, with the edit row in the middle).
    pub rows: i32,
    pub caps: Caps,
    /// The side panel's left edge, when every track shows and there is room beside them for the sample list.
    pub side_x: Option<i32>,
    /// How far a wider track's text is moved in from its left edge, to sit in the middle.
    pub pad: i32,
}

impl Layout {
    /// For a screen of this many screen pixels; `limit` (4 for "four at a time") bounds the tracks shown.
    pub fn new(width: i32, height: i32, caps: Caps, first: usize, limit: Option<usize>) -> Layout {
        let width = width.max(MIN_W);
        let track_w = track_width(&caps);
        let fit = ((width - NUM_W - 2) / track_w).max(1) as usize;
        let visible = fit.min(caps.channels).min(limit.unwrap_or(usize::MAX)).max(1);
        let first = first.min(caps.channels - visible);
        let mut rows = (height - TOP_H - STRIP_H) / ROW_H;
        if rows % 2 == 0 {
            rows -= 1;
        }
        // With every track showing, what's left over goes to a side panel, and a little to wider tracks.
        let base_w = track_w;
        let mut track_w = track_w;
        let mut side_x = None;
        let leftover = width - (NUM_W + 2 + visible as i32 * track_w);
        if visible == caps.channels && leftover >= SIDE_MIN {
            let side_w = leftover.min(SIDE_MAX);
            track_w += ((leftover - side_w) / visible as i32).min(WIDEN_MAX);
            side_x = Some(width - side_w);
        }
        Layout { width, height, track_w, first, visible, rows: rows.max(3), caps, side_x, pad: (track_w - base_w) / 2 }
    }

    /// Scrolls sideways just far enough for a track to show.
    pub fn follow(&mut self, channel: usize) {
        if channel < self.first {
            self.first = channel;
        } else if channel >= self.first + self.visible {
            self.first = channel + 1 - self.visible;
        }
    }

    pub fn pattern_y(&self) -> i32 {
        TOP_H + STRIP_H
    }

    pub fn row_y(&self, offset: i32) -> i32 {
        self.pattern_y() + (self.rows / 2 + offset) * ROW_H
    }

    pub fn track_x(&self, channel: usize) -> i32 {
        NUM_W + (channel - self.first) as i32 * self.track_w
    }

    /// The x of a field's first character in a track.
    pub fn field_x(&self, channel: usize, field: Field) -> i32 {
        self.track_x(channel) + 5 + self.pad + field_chars(&self.caps, field).0 * CHAR_W
    }

    /// What a point in the pattern is: how many rows from the edit row, the track and the field.
    pub fn hit(&self, x: i32, y: i32) -> Option<(i32, usize, Field)> {
        if y < self.pattern_y() || y >= self.pattern_y() + self.rows * ROW_H || x < NUM_W {
            return None;
        }
        let offset = (y - self.pattern_y()) / ROW_H - self.rows / 2;
        let slot = ((x - NUM_W) / self.track_w) as usize;
        if slot >= self.visible {
            return None;
        }
        let channel = self.first + slot;
        let in_track = x - self.track_x(channel) - 5 - self.pad;
        let char_at = in_track.div_euclid(CHAR_W);
        let field = [Field::Note, Field::SampleHigh, Field::SampleLow, Field::VolumeHigh, Field::VolumeLow, Field::Effect, Field::ParamHigh, Field::ParamLow]
            .into_iter()
            .filter(|f| self.caps.volume_column || !matches!(f, Field::VolumeHigh | Field::VolumeLow))
            .find(|&f| {
                let (start, n) = field_chars(&self.caps, f);
                (start..start + n).contains(&char_at)
            })
            .unwrap_or(if char_at < 4 { Field::Note } else if char_at < 7 { Field::SampleLow } else { Field::ParamLow });
        Some((offset, channel, field))
    }

    /// The side panel (the sample list over the wave), under the strip's height, when there is one.
    pub fn side(&self) -> Option<R> {
        self.side_x.map(|x| R::new(x, TOP_H, self.width - x, self.height - TOP_H))
    }

    /// The sample list in the side panel: a header's height down, as many rows as fit above the wave.
    pub fn sample_list(&self) -> Option<R> {
        let side = self.side()?;
        let rows = ((side.h - 12 - 40) / ROW_H).clamp(4, 40);
        Some(R::new(side.x + 2, side.y + 11, side.w - 4, rows * ROW_H))
    }

    /// The wave under the sample list.
    pub fn side_wave(&self) -> Option<R> {
        let (side, list) = (self.side()?, self.sample_list()?);
        Some(R::new(side.x + 2, list.y + list.h + 3, side.w - 4, (side.y + side.h - 3 - (list.y + list.h + 3)).max(8)))
    }

    /// The mute switch above a track.
    pub fn mute_rect(&self, channel: usize) -> R {
        R::new(self.track_x(channel) + 2, TOP_H + 2, 14, STRIP_H - 3)
    }
}

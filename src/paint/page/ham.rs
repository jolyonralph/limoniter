//! HAM6, HAM8 and HAM10 pictures. A HAM picture is edited in true colour (its layers are colours) and keeps its HAM values,
//! `(control << bits) | data` for each pixel. After a stroke each row it touched is encoded again from the
//! leftmost changed pixel to the row's end (HAM depends only on what is to the left on the row), so everything to the
//! left stays as it was. What is shown, saved as a PNG and measured is the HAM result, `ham_encode::decode`.
//!
//! The values can also be edited themselves (`set_ham_values_mode`): the page then has one indexed layer of values,
//! and exact tools set exact values. HAM10's ten bits don't fit an indexed layer, so it has no such view.

use super::*;
use crate::paint::ham_encode::{self, Options};
use std::cell::Cell;

/// What a HAM picture keeps beside its layers.
#[derive(Clone, Debug)]
pub struct HamState {
    /// The values as the Amiga has them, row by row. In the values view they are the layer's.
    pub values: Vec<u16>,
    /// 4 for HAM6, 6 for HAM8, 8 for HAM10: the data bits of a value.
    pub bits: u32,
    /// Editing the values themselves rather than colours.
    pub values_mode: bool,
    error: Cell<Option<f32>>,
}

impl HamState {
    pub fn new(pixels: usize, bits: u32) -> HamState {
        HamState { values: vec![0; pixels], bits, values_mode: false, error: Cell::new(None) }
    }
}

/// The part of a HAM stroke that is kept: the values as they were, and for each row the leftmost pixel painted since
/// the values were last worked out (`i32::MAX` for none).
#[derive(Clone, Debug)]
pub(super) struct HamStroke {
    pub before: Vec<u16>,
    pub fresh: Vec<i32>,
    /// The page's pixels the stroke has painted. Until the stroke ends they are shown in their own colours over the
    /// HAM picture, and the values are worked out once, when it ends.
    pub painted: Vec<bool>,
}

/// The picture's layers and values, kept for undoing a change between colours and values.
#[derive(Clone, Debug)]
pub struct ModeSnap {
    pub layers: Vec<Layer>,
    pub values: Vec<u16>,
    pub values_mode: bool,
    pub current: usize,
}

impl ModeSnap {
    pub(super) fn bytes(&self) -> usize {
        self.layers.iter().map(Layer::bytes).sum::<usize>() + self.values.len() * 2 + 64
    }
}

/// A HAM picture's mean error, and the values that made it, from a trial encoding.
pub struct Trial {
    pub values: Vec<u16>,
    pub error: f32,
}

/// The values view's bytes as values.
pub(in crate::paint) fn wide(values: &[u8]) -> Vec<u16> {
    values.iter().map(|&v| u16::from(v)).collect()
}

impl Page {
    pub fn is_ham(&self) -> bool {
        self.ham.is_some()
    }

    /// 4 for HAM6, 6 for HAM8 and 8 for HAM10.
    pub fn ham_bits(&self) -> Option<u32> {
        self.ham.as_ref().map(|h| h.bits)
    }

    pub fn ham_name(&self) -> Option<&'static str> {
        self.ham.as_ref().map(|h| match h.bits {
            4 => "HAM6",
            8 => "HAM10",
            _ => "HAM8",
        })
    }

    /// Whether the values themselves can be edited: a layer holds eight bits a pixel.
    pub fn ham_values_editable(&self) -> bool {
        self.ham.as_ref().is_some_and(|h| h.bits < 8)
    }

    /// Whether the values themselves are being edited.
    pub fn ham_values_mode(&self) -> bool {
        self.ham.as_ref().is_some_and(|h| h.values_mode)
    }

    pub(super) fn ham_colour_mode(&self) -> bool {
        self.ham.as_ref().is_some_and(|h| !h.values_mode)
    }

    /// How many values there can be (and so how many colours the values view's palette offers).
    pub fn ham_value_count(&self) -> Option<usize> {
        self.ham.as_ref().map(|h| 1usize << (h.bits + 2))
    }

    /// The picture's HAM values: the kept ones, or in the values view those the layers hold.
    pub fn ham_values(&self) -> Option<Vec<u16>> {
        let h = self.ham.as_ref()?;
        Some(if h.values_mode { wide(&flatten::composite_all(self).index) } else { h.values.clone() })
    }

    /// The colour a swatch of this value shows: the base colour, or the changed level on its own channel.
    pub fn ham_value_colour(&self, value: u8) -> Rgb {
        let Some(bits) = self.ham_bits() else { return self.palette.get(value) };
        let data = value & ((1u16 << bits) - 1) as u8;
        let level = if bits == 4 { crate::paint::ilbm::widen4(data) } else { (data << 2) | (data >> 4) };
        match value >> bits {
            0 => self.palette.get(data),
            1 => [0, 0, level],
            2 => [level, 0, 0],
            _ => [0, level, 0],
        }
    }

    /// The colour of palette index `i`, or in the values view the swatch of value `i`.
    pub fn ham_value_colour_if_values(&self, i: u8) -> Rgb {
        if self.ham_values_mode() { self.ham_value_colour(i) } else { self.palette.get(i) }
    }

    /// Sets the values of a page just made (an opened file): the layer becomes what they show.
    pub fn ham_load_values(&mut self, values: Vec<u16>) -> bool {
        let Some(h) = &mut self.ham else { return false };
        if values.len() != self.width * self.height {
            return false;
        }
        let seen = ham_encode::decode(&values, self.width, &self.palette.colours, h.bits);
        h.values = values;
        h.error.set(None);
        if let Some(layer) = self.layers.first_mut() {
            layer.surface = Surface::Rgb(seen);
            layer.mask.fill(255);
        }
        true
    }

    /// Sets the kept values only (an opened OpenRaster file, whose layers are the colours as they were painted).
    pub fn ham_keep_values(&mut self, values: Vec<u16>) -> bool {
        let Some(h) = &mut self.ham else { return false };
        if values.len() != self.width * self.height {
            return false;
        }
        h.values = values;
        h.error.set(None);
        true
    }

    /// Works the values out from the colours as painted, with no history (a picture just made from colours).
    pub fn ham_encode_fresh(&mut self, o: &Options) {
        if self.ham_colour_mode() {
            let all = |_: usize| 0;
            self.ham_encode_into(0..self.height, &all, o);
        }
    }

    /// The mean error between the colours as painted and the HAM result (Oklab), as the status line shows it.
    pub fn ham_error(&self) -> Option<f32> {
        let h = self.ham.as_ref().filter(|h| !h.values_mode)?;
        if let Some(e) = h.error.get() {
            return Some(e);
        }
        let rgb = flatten::composite_all(self).rgb;
        let e = ham_encode::error(&rgb, &h.values, self.width, &self.palette.colours, h.bits);
        h.error.set(Some(e));
        Some(e)
    }

    /// Encodes `rows` (each from `from(row)`) into the kept values from the layers' colours. True when anything
    /// changed.
    fn ham_encode_into(&mut self, rows: std::ops::Range<usize>, from: &dyn Fn(usize) -> usize, o: &Options) -> bool {
        let Some(bits) = self.ham_bits() else { return false };
        let (w, rows) = (self.width, rows.start..rows.end.min(self.height));
        if rows.is_empty() {
            return false;
        }
        let mut flat = Flat::new(self);
        flatten::composite_rect(self, &mut flat, Rect::new(0, rows.start as i32, w as i32, rows.end as i32));
        let Some(ham) = self.ham.as_mut() else { return false };
        let mut values = std::mem::take(&mut ham.values);
        let before = values[rows.start * w..rows.end * w].to_vec();
        ham_encode::encode_rows(&flat.rgb, w, &self.palette.colours, bits, &mut values, rows.clone(), from, o);
        let changed = values[rows.start * w..rows.end * w] != before[..];
        if let Some(ham) = self.ham.as_mut() {
            ham.values = values;
            ham.error.set(None);
        }
        changed
    }

    /// As `ham_encode_into`, giving the change as a history edit.
    fn ham_encode_edit(&mut self, rows: std::ops::Range<usize>, from: &dyn Fn(usize) -> usize, o: &Options) -> Option<Edit> {
        let w = self.width;
        let rows = rows.start..rows.end.min(self.height);
        if rows.is_empty() {
            return None;
        }
        let before = self.ham.as_ref()?.values[rows.start * w..rows.end * w].to_vec();
        if !self.ham_encode_into(rows.clone(), from, o) {
            return None;
        }
        let after = self.ham.as_ref()?.values[rows.start * w..rows.end * w].to_vec();
        Some(Edit::HamRows { y0: rows.start, before, after })
    }

    /// After edits that were just made: the values worked out again for what they changed (all of the page, unless
    /// they only changed pixels), as one more edit of the same step.
    pub(super) fn ham_after(&mut self, edits: &[Edit]) -> Option<Edit> {
        if !self.ham_colour_mode() {
            return None;
        }
        let (w, h) = (self.width, self.height);
        let mut from = vec![i32::MAX; h];
        for e in edits {
            match e {
                Edit::Pixels { .. } => {
                    let r = self.touched(e);
                    for y in r.y0.max(0)..r.y1.min(h as i32) {
                        from[y as usize] = from[y as usize].min(r.x0.max(0));
                    }
                }
                Edit::HamRows { .. } | Edit::HamMode { .. } => {}
                _ => from.fill(0),
            }
        }
        let first = from.iter().position(|&x| x != i32::MAX)?;
        let last = from.iter().rposition(|&x| x != i32::MAX)?;
        self.ham_encode_edit(first..last + 1, &|y| if from[y] == i32::MAX { w } else { from[y] as usize }, &Options::quick())
    }

    /// Starts keeping what a stroke needs of the values.
    pub(super) fn ham_begin(&self) -> Option<HamStroke> {
        let h = self.ham.as_ref().filter(|h| !h.values_mode)?;
        Some(HamStroke { before: h.values.clone(), fresh: vec![i32::MAX; self.height], painted: vec![false; self.width * self.height] })
    }

    /// Notes that a pixel was painted at (x, y) of the page.
    pub(super) fn ham_mark(stroke: &mut Option<Stroke>, x: i32, y: i32) {
        if let Some(hs) = stroke.as_mut().and_then(|s| s.ham.as_mut())
            && let Some(f) = usize::try_from(y).ok().and_then(|y| hs.fresh.get_mut(y))
        {
            *f = (*f).min(x.max(0));
            let w = hs.painted.len() / hs.fresh.len().max(1);
            if let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y))
                && x < w
                && let Some(p) = hs.painted.get_mut(y * w + x)
            {
                *p = true;
            }
        }
    }

    /// While a stroke is open on a HAM picture: the pixels it has painted, shown in their own colours.
    pub(crate) fn ham_painted(&self) -> Option<&[bool]> {
        self.stroke.as_ref()?.ham.as_ref().map(|hs| hs.painted.as_slice())
    }

    /// Works the values out for what the open stroke has painted since last time, so that the picture shows the HAM
    /// result while the pen moves. Gives the rectangle of the page that now looks different.
    pub fn ham_live(&mut self) -> Option<Rect> {
        let mut fresh = std::mem::take(&mut self.stroke.as_mut()?.ham.as_mut()?.fresh);
        let first = fresh.iter().position(|&x| x != i32::MAX);
        let last = fresh.iter().rposition(|&x| x != i32::MAX);
        let mut rect = None;
        if let (Some(a), Some(b)) = (first, last) {
            let w = self.width;
            self.ham_encode_into(a..b + 1, &|y| if fresh[y] == i32::MAX { w } else { fresh[y] as usize }, &Options::quick());
            let x0 = fresh[a..=b].iter().copied().filter(|&x| x != i32::MAX).min().unwrap_or(0);
            rect = Some(Rect::new(x0, a as i32, w as i32, b as i32 + 1));
        }
        fresh.fill(i32::MAX);
        if let Some(hs) = self.stroke.as_mut().and_then(|s| s.ham.as_mut()) {
            hs.fresh = fresh;
        }
        rect
    }

    /// The stroke has ended (and `ham_live` has been called): what changed in the values is the edit to keep.
    pub(super) fn ham_finish(&mut self, hs: HamStroke) -> Option<Edit> {
        let w = self.width;
        let now = &self.ham.as_ref()?.values;
        let differ = |y: usize| now[y * w..(y + 1) * w] != hs.before[y * w..(y + 1) * w];
        let first = (0..self.height).find(|&y| differ(y))?;
        let last = (0..self.height).rfind(|&y| differ(y))?;
        Some(Edit::HamRows { y0: first, before: hs.before[first * w..(last + 1) * w].to_vec(), after: now[first * w..(last + 1) * w].to_vec() })
    }

    /// Puts the values back as a stroke found them (the stroke is given up).
    pub(super) fn ham_restore(&mut self, hs: HamStroke) {
        if let Some(h) = &mut self.ham
            && hs.before.len() == h.values.len()
        {
            h.values = hs.before;
            h.error.set(None);
        }
    }

    pub(super) fn ham_forget_error(&self) {
        if let Some(h) = &self.ham {
            h.error.set(None);
        }
    }

    pub(super) fn apply_ham(&mut self, edit: &Edit, forward: bool) {
        match edit {
            Edit::HamRows { y0, before, after } => {
                let rows = if forward { after } else { before };
                let at = y0 * self.width;
                if let Some(h) = &mut self.ham
                    && at + rows.len() <= h.values.len()
                {
                    h.values[at..at + rows.len()].copy_from_slice(rows);
                }
            }
            Edit::HamMode { before, after } => {
                let s = if forward { after } else { before };
                self.layers = s.layers.clone();
                self.current = s.current.min(self.layers.len().saturating_sub(1));
                if let Some(h) = &mut self.ham {
                    h.values = s.values.clone();
                    h.values_mode = s.values_mode;
                }
                self.plane = None;
                self.plane_view = PlaneView::default();
            }
            _ => {}
        }
        self.ham_forget_error();
    }

    /// Changes between editing colours (true colour layers, the HAM result shown) and editing the HAM values
    /// themselves (one layer of values). Going to colours merges the layers into the one the values show. One undo
    /// step. False when the picture isn't HAM or is already in that view.
    pub fn set_ham_values_mode(&mut self, on: bool) -> bool {
        if self.ham.as_ref().is_none_or(|h| h.values_mode == on) || on && !self.ham_values_editable() {
            return false;
        }
        self.cancel_stroke();
        let Some(h) = &self.ham else { return false };
        let was = self.current;
        let before = ModeSnap { layers: self.layers.clone(), values: h.values.clone(), values_mode: h.values_mode, current: self.current };
        let n = self.width * self.height;
        let after = if on {
            let mut layer = Layer::transparent(self.width, self.height, true, crate::i18n::tr("HAM values"));
            layer.surface = Surface::Indexed(h.values.iter().map(|&v| v as u8).collect());
            layer.mask = vec![255; n];
            ModeSnap { layers: vec![layer], values: h.values.clone(), values_mode: true, current: 0 }
        } else {
            let values = wide(&flatten::composite_all(self).index);
            let seen = ham_encode::decode(&values, self.width, &self.palette.colours, h.bits);
            let mut layer = Layer::transparent(self.width, self.height, false, crate::i18n::tr("Background"));
            layer.surface = Surface::Rgb(seen);
            layer.mask = vec![255; n];
            ModeSnap { layers: vec![layer], values, values_mode: false, current: 0 }
        };
        let edit = Edit::HamMode { before: Box::new(before), after: Box::new(after) };
        self.apply(&edit, true);
        let name = if on { "Edit HAM values" } else { "Edit colours" };
        self.history.push(Step { name: name.to_string(), edits: vec![edit], current: (was, 0) });
        true
    }

    /// The picture's own colours, where a trial encoding with `palette` (or the page's) and these options is made
    /// from them, with its error: for showing before and after. None when the picture isn't in its colour view.
    pub fn ham_trial(&self, palette: Option<&[Rgb]>, o: &Options) -> Option<Trial> {
        let h = self.ham.as_ref().filter(|h| !h.values_mode)?;
        let rgb = flatten::composite_all(self).rgb;
        let colours = palette.unwrap_or(&self.palette.colours);
        let w = self.width;
        let mut values = vec![0u16; rgb.len()];
        ham_encode::encode_rows(&rgb, w, colours, h.bits, &mut values, 0..self.height, &|_| 0, o);
        let error = ham_encode::error(&rgb, &values, w, colours, h.bits);
        Some(Trial { values, error })
    }

    /// A base palette chosen for this picture, keeping the colours that are locked.
    pub fn ham_find_base(&self, o: &Options) -> Option<Vec<Rgb>> {
        let h = self.ham.as_ref().filter(|h| !h.values_mode)?;
        let rgb = flatten::composite_all(self).rgb;
        let fixed: Vec<Option<Rgb>> = self.palette.colours.iter().enumerate().map(|(i, &c)| self.palette.locked.get(i).copied().unwrap_or(false).then_some(c)).collect();
        Some(ham_encode::base_palette(&rgb, self.width, h.bits, &fixed, o))
    }

    /// Encodes the whole picture again with these options and, if given, these base colours: one undo step.
    pub fn ham_reencode(&mut self, base: Option<Vec<Rgb>>, o: &Options) -> bool {
        if !self.ham_colour_mode() {
            return false;
        }
        let mut edits = Vec::new();
        if let Some(colours) = base.filter(|c| *c != self.palette.colours) {
            let mut after = self.palette.clone();
            let keep = after.colours.len();
            after.colours = colours;
            after.colours.resize(keep, [0, 0, 0]);
            edits.push(Edit::Palette { before: Box::new(self.palette.clone()), after: Box::new(after) });
            self.apply(&edits[0], true);
        }
        let before = self.ham.as_ref().map(|h| h.values.clone()).unwrap_or_default();
        // Every value is worked out again, so the old ones can't count as what was held.
        if let Some(ham) = self.ham.as_mut() {
            ham.values.fill(0);
        }
        self.ham_encode_into(0..self.height, &|_| 0, o);
        let after = self.ham.as_ref().map(|h| h.values.clone()).unwrap_or_default();
        if after != before {
            edits.push(Edit::HamRows { y0: 0, before, after });
        }
        if edits.is_empty() {
            return false;
        }
        let current = self.current;
        self.history.push(Step { name: "Re-encode HAM".to_string(), edits, current: (current, current) });
        true
    }
}

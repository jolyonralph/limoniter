//! Layer masks: a grey picture beside a layer, one byte a pixel, that says how much of each of its pixels is seen
//! (255 all of it, 0 none, between part of it). It is kept apart from the layer's own coverage (`Layer::mask`), so
//! painting the mask never changes the layer's pixels, and it can be turned off, applied (baked into the layer) or
//! deleted. On a picture of palette colours a pixel is either seen or not, so there the mask counts as hiding below
//! 128 and showing from 128 up; on true colour and HAM pictures it blends.
//!
//! While `Page::masking.edit` is on and the current layer has a mask, a stroke paints the mask instead of the layer:
//! each colour as its brightness, taking paint off as black.

use super::*;

/// A layer's mask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GreyMask {
    /// How much of each pixel is seen, in the layer's own places, 0 to 255.
    pub grey: Vec<u8>,
    /// Off keeps the mask but doesn't use it.
    pub on: bool,
}

/// How a new mask starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskStart {
    ShowAll,
    HideAll,
}

/// What is painted and shown of masks. For looking only: never saved and never undone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaskView {
    /// Paint the current layer's mask (when it has one) rather than its pixels.
    pub edit: bool,
    /// Tint what the current layer's mask hides, over the picture.
    pub show: bool,
}

/// A colour's brightness, 0 to 255, as the mask takes it.
pub fn brightness(c: Rgb) -> u8 {
    ((u32::from(c[0]) * 299 + u32::from(c[1]) * 587 + u32::from(c[2]) * 114 + 500) / 1000) as u8
}

impl GreyMask {
    pub fn filled(n: usize, value: u8) -> GreyMask {
        GreyMask { grey: vec![value; n], on: true }
    }

    /// The mask of a layer whose pixels moved: each new place takes the old place `from` gives, or shows where
    /// there is none.
    pub fn remapped(&self, n: usize, from: impl Fn(usize) -> Option<usize>) -> GreyMask {
        GreyMask { grey: (0..n).map(|i| from(i).and_then(|j| self.grey.get(j).copied()).unwrap_or(255)).collect(), on: self.on }
    }
}

impl Layer {
    /// How much of the pixel at the layer's own place `i` is seen: its coverage, with the mask (when it is on) taken
    /// into account.
    pub fn seen_alpha(&self, i: usize) -> u8 {
        let a = self.mask[i];
        match &self.grey {
            Some(g) if g.on && a > 0 => {
                let m = g.grey.get(i).copied().unwrap_or(255);
                if matches!(self.surface, Surface::Indexed(_)) {
                    if m < 128 { 0 } else { a }
                } else {
                    ((u32::from(a) * u32::from(m) + 127) / 255) as u8
                }
            }
            _ => a,
        }
    }

    /// `seen_alpha` at a pixel of the page.
    pub fn seen_alpha_at(&self, x: i32, y: i32) -> u8 {
        self.local(x, y).map_or(0, |i| self.seen_alpha(i))
    }

    /// The mask's value at a pixel of the page, if the layer has a mask and covers the pixel.
    pub fn mask_at(&self, x: i32, y: i32) -> Option<u8> {
        let i = self.local(x, y)?;
        self.grey.as_ref().map(|g| g.grey[i])
    }
}

impl Page {
    /// The mask being painted: the current layer's, when masks are being edited and it has one.
    pub fn mask_edited(&self) -> Option<&GreyMask> {
        if self.masking.edit { self.layers.get(self.current)?.grey.as_ref() } else { None }
    }

    /// An ink as the mask paints it: grey, as light as the colour.
    pub(super) fn mask_ink(&self, ink: Ink) -> Ink {
        let c = match ink {
            Ink::Rgb(c) => c,
            Ink::Index(i) if usize::from(i) < self.palette.len() => self.palette.get(i),
            Ink::Index(_) => [0, 0, 0],
        };
        let g = brightness(c);
        Ink::Rgb([g, g, g])
    }

    /// For a stroke starting on this layer: the mask as it is, if the stroke paints the mask.
    pub(super) fn mask_stroke_start(&self, layer: usize) -> Option<Vec<u8>> {
        if !self.masking.edit {
            return None;
        }
        self.layers[layer].grey.as_ref().map(|g| g.grey.clone())
    }

    /// Paints one place of the mask in a mask stroke.
    pub(super) fn plot_mask(&mut self, i: usize, x: i32, y: i32, ink: Ink) -> bool {
        let Ink::Rgb(c) = self.mask_ink(ink) else { return false };
        let Some(stroke) = &mut self.stroke else { return false };
        let layer = &mut self.layers[stroke.layer];
        let Some(g) = &mut layer.grey else { return false };
        g.grey[i] = c[0];
        let (lx, ly) = (x - layer.props.offset.0, y - layer.props.offset.1);
        stroke.dirty = stroke.dirty.with_point(lx, ly);
        Self::ham_mark(&mut self.stroke, x, y);
        true
    }

    /// Ends a stroke that painted the mask: one step holding the mask before and after, with the format's cell rules
    /// applied to what is now seen and a HAM picture's values worked out again.
    pub(super) fn end_mask_stroke(&mut self, mut stroke: Stroke, before: Vec<u8>) -> Option<Rect> {
        let at = stroke.layer;
        if stroke.dirty.is_empty() {
            if let Some(hs) = stroke.ham.take() {
                self.ham_restore(hs);
            }
            return None;
        }
        let offset = self.layers[at].props.offset;
        let mut fixed = Rect::empty();
        if let (Some(rule), Some(seen_before)) = (self.format.cells, stroke.before_seen.take()) {
            // What the mask now lets through may ask a cell for too many colours, as painting would.
            let mut after = flatten::flatten(self).index;
            let dirty = stroke.dirty.shifted(offset.0, offset.1);
            let changes = format::enforce(&rule, self.format.clash, &self.palette, self.background, (self.width, self.height), &seen_before, &mut after, dirty);
            let layer = &mut self.layers[at];
            for (x, y, c) in changes {
                if let Some(i) = layer.local(x, y) {
                    layer.put(i, Ink::Index(c));
                    fixed = fixed.with_point(x - offset.0, y - offset.1);
                }
            }
        }
        let on = self.layers[at].grey.as_ref().is_none_or(|g| g.on);
        let mut edits = vec![Edit::Grey { layer: at, before: Some(Box::new(GreyMask { grey: before, on })), after: self.layers[at].grey.clone().map(Box::new) }];
        if !fixed.is_empty() {
            edits.push(Edit::Pixels { layer: at, before: stroke.before.crop(fixed), after: self.layers[at].copy_block(fixed) });
        }
        let mut shown = stroke.dirty.union(fixed).shifted(offset.0, offset.1).intersect(self.rect());
        if let Some(hs) = stroke.ham.take() {
            if let Some(e) = self.ham_finish(hs) {
                edits.push(e);
            }
            shown.x1 = self.width as i32;
        }
        self.ham_forget_error();
        self.history.push(Step { name: stroke.name, edits, current: (at, at) });
        Some(shown)
    }

    /// A fill on the mask takes the places joined to the start with the same grey.
    pub(super) fn mask_fill_region(&self, x: i32, y: i32) -> Vec<Pt> {
        let layer = &self.layers[self.current];
        let (w, h) = (self.width as i32, self.height as i32);
        if x < 0 || y < 0 || x >= w || y >= h {
            return Vec::new();
        }
        let start = layer.mask_at(x, y);
        raster::flood(w, h, (x, y), |px, py| layer.mask_at(px, py) == start)
    }

    /// When a merge has put this layer's mask into its pixels: the mask goes.
    pub(super) fn mask_merged(&self, at: usize) -> Option<Edit> {
        let g = self.layers[at].grey.as_ref()?;
        Some(Edit::Grey { layer: at, before: Some(Box::new(g.clone())), after: None })
    }

    /// The edits that bake a layer's mask into its pixels and take the mask away (none if it has no mask). A mask
    /// that is off is simply taken away.
    pub(super) fn mask_baked(&self, at: usize) -> Vec<Edit> {
        let Some(g) = &self.layers[at].grey else { return Vec::new() };
        let mut edits = Vec::new();
        if g.on {
            edits.push(self.rewrite(at, |l| {
                l.mask = (0..l.mask.len()).map(|i| l.seen_alpha(i)).collect();
            }));
        }
        edits.extend(self.mask_merged(at));
        edits
    }

    fn mask_commit(&mut self, name: &str, after: Option<GreyMask>) -> bool {
        let at = self.current;
        let Some(layer) = self.layers.get(at) else { return false };
        if layer.props.locked || layer.grey == after {
            return false;
        }
        let edit = Edit::Grey { layer: at, before: layer.grey.clone().map(Box::new), after: after.map(Box::new) };
        self.commit(name, vec![edit], at);
        true
    }

    /// Gives the current layer a mask that shows all of it or hides all of it, and paints the mask from now on: one
    /// step. False if it has a mask already.
    pub fn add_mask(&mut self, start: MaskStart) -> bool {
        let Some(layer) = self.layers.get(self.current) else { return false };
        if layer.grey.is_some() {
            return false;
        }
        let g = GreyMask::filled(layer.mask.len(), if start == MaskStart::ShowAll { 255 } else { 0 });
        let done = self.mask_commit("Add mask", Some(g));
        self.masking.edit |= done;
        done
    }

    /// Gives the current layer a mask that shows what `inside` says (in the page's places) and hides the rest.
    pub fn add_mask_from(&mut self, inside: impl Fn(i32, i32) -> bool) -> bool {
        let Some(layer) = self.layers.get(self.current) else { return false };
        if layer.grey.is_some() {
            return false;
        }
        let (w, (ox, oy)) = (layer.width, layer.props.offset);
        let grey = (0..layer.mask.len()).map(|i| if inside((i % w) as i32 + ox, (i / w) as i32 + oy) { 255 } else { 0 }).collect();
        let done = self.mask_commit("Add mask from selection", Some(GreyMask { grey, on: true }));
        self.masking.edit |= done;
        done
    }

    /// Turns the current layer's mask off (kept but not used) or on again: one step.
    pub fn set_mask_on(&mut self, on: bool) -> bool {
        let Some(g) = self.layers.get(self.current).and_then(|l| l.grey.clone()) else { return false };
        self.mask_commit(if on { "Turn the mask on" } else { "Turn the mask off" }, Some(GreyMask { on, ..g }))
    }

    /// Takes the current layer's mask away, unused: one step.
    pub fn delete_mask(&mut self) -> bool {
        let done = self.mask_commit("Delete mask", None);
        if done {
            self.masking.edit = false;
        }
        done
    }

    /// Bakes the current layer's mask into its pixels (what it hid is cleared, what it partly hid is part clear on a
    /// picture of colours) and takes it away: one step.
    pub fn apply_mask(&mut self) -> bool {
        let at = self.current;
        let Some(layer) = self.layers.get(at) else { return false };
        if layer.props.locked || layer.grey.is_none() {
            return false;
        }
        // An applied mask is used whether or not it was on.
        let mut edits = Vec::new();
        let mut copy = layer.clone();
        if let Some(g) = &mut copy.grey {
            g.on = true;
        }
        let full = copy.full();
        let before = layer.copy_block(full);
        copy.mask = (0..copy.mask.len()).map(|i| copy.seen_alpha(i)).collect();
        edits.push(Edit::Pixels { layer: at, before, after: copy.copy_block(full) });
        edits.extend(self.mask_merged(at));
        self.commit("Apply mask", edits, at);
        self.masking.edit = false;
        true
    }
}

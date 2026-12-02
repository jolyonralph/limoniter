//! A change of the picture's size (crop, resize, canvas size): the whole page before and after, as one undo step.

use super::*;

/// What a change of size replaces: the size, every layer, the HAM values and the cells' FLASH.
#[derive(Clone, Debug)]
pub struct WholeSnap {
    pub width: usize,
    pub height: usize,
    pub layers: Vec<Layer>,
    pub ham_values: Option<Vec<u8>>,
    pub flash: Vec<bool>,
}

impl WholeSnap {
    pub(super) fn bytes(&self) -> usize {
        self.layers.iter().map(Layer::bytes).sum::<usize>() + self.ham_values.as_ref().map_or(0, Vec::len) + self.flash.len() + 64
    }
}

impl Page {
    fn whole_snap(&self) -> WholeSnap {
        WholeSnap { width: self.width, height: self.height, layers: self.layers.clone(), ham_values: self.ham.as_ref().map(|h| h.values.clone()), flash: self.flash.clone() }
    }

    pub(super) fn apply_whole(&mut self, snap: &WholeSnap) {
        self.width = snap.width;
        self.height = snap.height;
        self.format.width = snap.width;
        self.format.height = snap.height;
        self.layers = snap.layers.clone();
        self.flash = snap.flash.clone();
        if let (Some(h), Some(v)) = (&mut self.ham, &snap.ham_values) {
            h.values = v.clone();
        }
        self.current = self.current.min(self.layers.len().saturating_sub(1));
        self.stroke = None;
    }

    /// Puts a new size and layers in place of the old, as one undo step.
    pub fn replace_whole(&mut self, name: &str, after: WholeSnap) {
        self.cancel_stroke();
        let before = self.whole_snap();
        let edit = Edit::Whole { before: Box::new(before), after: Box::new(after) };
        self.apply(&edit, true);
        let current = self.current;
        self.history.push(Step { name: name.to_string(), edits: vec![edit], current: (current, current) });
    }
}

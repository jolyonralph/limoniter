//! Steps the selection commands need of the page: the selected pixels copied or cut to a new layer, and a layer
//! moved by the arrow keys. Each is one undo step.

use super::*;

impl Page {
    /// The current layer's pixels at these places of the page put on a new layer above it, which becomes the current
    /// layer. With `cut` they leave the current layer: cleared, or on the bottom layer replaced by `fill` when there is
    /// one. One step. False when nothing would be copied, or a cut is asked of a locked layer.
    pub fn selection_to_layer(&mut self, points: &[Pt], cut: bool, fill: Option<Ink>, name: &str) -> bool {
        let from = self.current;
        let src = &self.layers[from];
        if cut && src.props.locked {
            return false;
        }
        let mut layer = self.new_layer_like(name);
        let mut any = false;
        for &(x, y) in points {
            let (Some(ink), Some(i)) = (src.ink_at(x, y), layer.local(x, y)) else { continue };
            layer.put(i, ink);
            layer.mask[i] = src.alpha_at(x, y);
            any = true;
        }
        if !any {
            return false;
        }
        let mut edits = Vec::new();
        if cut {
            let fill = fill.and_then(|f| self.resolve(f));
            edits.push(self.rewrite(from, |l| {
                for &(x, y) in points {
                    let Some(i) = l.local(x, y) else { continue };
                    match fill {
                        Some(ink) => l.put(i, ink),
                        None => l.mask[i] = 0,
                    }
                }
            }));
        }
        edits.push(Edit::Insert { at: from + 1, layer: Box::new(layer) });
        self.commit(if cut { "Cut to a new layer" } else { "Copy to a new layer" }, edits, from + 1);
        true
    }

    /// Puts a layer's top left corner at `offset` on the page: one step, named so that a run of nudges can be told.
    pub fn nudge_layer_to(&mut self, at: usize, offset: (i32, i32)) -> bool {
        let Some(layer) = self.layers.get(at) else { return false };
        if layer.props.locked || layer.props.offset == offset {
            return false;
        }
        let after = Props { offset, ..layer.props.clone() };
        self.commit(NUDGE_LAYER, vec![Edit::Props { layer: at, before: layer.props.clone(), after }], self.current);
        true
    }
}

/// The name of the step a layer's nudge makes.
pub const NUDGE_LAYER: &str = "Nudge the layer";

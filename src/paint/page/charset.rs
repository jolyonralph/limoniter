//! A page that is a character set: its first layer is the sheet of glyphs (see `font_sheet`), read out as one grid of
//! colour numbers and put back as one undo step. Everything else about the page is Paint's own.

use super::*;

impl Page {
    /// The first layer's pixels as a grid the size of the page, where it's a palette picture.
    pub fn sheet_pixels(&self) -> Option<Vec<u8>> {
        let layer = self.layers.first()?;
        let Surface::Indexed(v) = &layer.surface else { return None };
        let mut out = vec![0u8; self.width * self.height];
        for y in 0..self.height {
            for x in 0..self.width {
                if let Some(i) = layer.local(x as i32, y as i32) {
                    out[y * self.width + x] = v[i];
                }
            }
        }
        Some(out)
    }

    /// The first layer's pixels replaced by a grid, as one undo step; false if nothing changed.
    pub fn set_sheet_pixels(&mut self, name: &str, pixels: &[u8]) -> bool {
        if pixels.len() != self.width * self.height || self.layers.is_empty() || self.layers[0].props.locked {
            return false;
        }
        self.cancel_stroke();
        let before = self.whole_snap();
        let mut snap = self.whole_snap();
        let (w, h) = (self.width, self.height);
        let layer = &mut snap.layers[0];
        let places: Vec<(usize, usize)> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter_map(|(x, y)| layer.local(x as i32, y as i32).map(|i| (i, y * w + x))).collect();
        if let Surface::Indexed(v) = &mut layer.surface {
            for &(i, at) in &places {
                v[i] = pixels[at];
                layer.mask[i] = 255;
            }
        }
        if snap.layers[0].surface == before.layers[0].surface && snap.layers[0].mask == before.layers[0].mask {
            return false;
        }
        self.replace_whole(name, snap);
        true
    }
}

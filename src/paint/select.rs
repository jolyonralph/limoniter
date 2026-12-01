//! Selections: a set of the picture's pixels that painting is kept inside, made as a rectangle, an ellipse, a lasso
//! or a magic wand, with the edge that the screen draws as marching ants. Plain data, so everything is testable.

use super::page::Rect;
use super::raster::{self, Pt};

/// Which pixels are selected, over a picture of this size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub width: usize,
    pub height: usize,
    mask: Vec<bool>,
    /// The smallest rectangle holding every selected pixel.
    pub bounds: Rect,
    /// The pixels on the edge, each with the side that faces out: 0 top, 1 right, 2 bottom, 3 left.
    edges: Vec<(i32, i32, u8)>,
}

/// How a new selection joins the one there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Replace,
    Add,
    Subtract,
}

impl Selection {
    /// Nothing selected.
    pub fn empty(width: usize, height: usize) -> Selection {
        Selection { width, height, mask: vec![false; width * height], bounds: Rect::empty(), edges: Vec::new() }
    }

    fn from_mask(width: usize, height: usize, mask: Vec<bool>) -> Selection {
        let mut s = Selection { width, height, mask, bounds: Rect::empty(), edges: Vec::new() };
        s.measure();
        s
    }

    /// Works out the bounds and the edge again.
    fn measure(&mut self) {
        let (w, h) = (self.width as i32, self.height as i32);
        let mut bounds = Rect::empty();
        let mut edges = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if !self.mask[(y * w + x) as usize] {
                    continue;
                }
                bounds = bounds.union(Rect::new(x, y, x + 1, y + 1));
                for (side, (dx, dy)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate() {
                    if !self.contains(x + dx, y + dy) {
                        edges.push((x, y, side as u8));
                    }
                }
            }
        }
        self.bounds = bounds;
        self.edges = edges;
    }

    pub fn from_fn(width: usize, height: usize, inside: impl Fn(i32, i32) -> bool) -> Selection {
        let mut mask = Vec::with_capacity(width * height);
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                mask.push(inside(x, y));
            }
        }
        Selection::from_mask(width, height, mask)
    }

    pub fn all(width: usize, height: usize) -> Selection {
        Selection::from_mask(width, height, vec![true; width * height])
    }

    /// A rectangle (any two corners, both in).
    pub fn rectangle(width: usize, height: usize, a: Pt, b: Pt) -> Selection {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        Selection::from_fn(width, height, |x, y| x >= x0 && x <= x1 && y >= y0 && y <= y1)
    }

    /// The ellipse that just fits the rectangle between two corners.
    pub fn ellipse(width: usize, height: usize, a: Pt, b: Pt) -> Selection {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let (rx, ry) = ((x1 - x0 + 1) as f64 / 2.0, (y1 - y0 + 1) as f64 / 2.0);
        let (cx, cy) = (f64::from(x0) + rx - 0.5, f64::from(y0) + ry - 0.5);
        Selection::from_fn(width, height, |x, y| {
            let (u, v) = ((f64::from(x) - cx) / rx, (f64::from(y) - cy) / ry);
            u * u + v * v <= 1.0
        })
    }

    /// What a lasso or polygon encloses, the edge pixels in.
    pub fn polygon(width: usize, height: usize, corners: &[Pt]) -> Selection {
        let shape = raster::polygon(corners);
        let mut mask = vec![false; width * height];
        for (x, y) in shape.fill {
            if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                mask[y as usize * width + x as usize] = true;
            }
        }
        Selection::from_mask(width, height, mask)
    }

    /// The magic wand: the pixels with the same key as the one clicked (a palette index, say), those joined to it
    /// or, not contiguous, all over the picture. `key` is None for a pixel with nothing on it.
    pub fn wand(width: usize, height: usize, at: Pt, contiguous: bool, key: impl Fn(i32, i32) -> Option<u32>) -> Selection {
        if at.0 < 0 || at.1 < 0 || at.0 >= width as i32 || at.1 >= height as i32 {
            return Selection::empty(width, height);
        }
        let want = key(at.0, at.1);
        if contiguous {
            let points = raster::flood(width as i32, height as i32, at, |x, y| key(x, y) == want);
            let mut mask = vec![false; width * height];
            for (x, y) in points {
                mask[y as usize * width + x as usize] = true;
            }
            Selection::from_mask(width, height, mask)
        } else {
            Selection::from_fn(width, height, |x, y| key(x, y) == want)
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height && self.mask[y as usize * self.width + x as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.bounds.is_empty()
    }

    pub fn count(&self) -> usize {
        self.mask.iter().filter(|m| **m).count()
    }

    /// Every selected pixel, row by row.
    pub fn points(&self) -> Vec<Pt> {
        let w = self.width as i32;
        (0..self.mask.len() as i32).filter(|&i| self.mask[i as usize]).map(|i| (i % w, i / w)).collect()
    }

    /// What is selected becomes not, and the other way about.
    pub fn invert(&self) -> Selection {
        Selection::from_mask(self.width, self.height, self.mask.iter().map(|m| !m).collect())
    }

    /// This one joined with a new one.
    pub fn join(&self, new: &Selection, how: Join) -> Selection {
        match how {
            Join::Replace => new.clone(),
            Join::Add => Selection::from_mask(self.width, self.height, self.mask.iter().zip(&new.mask).map(|(a, b)| *a || *b).collect()),
            Join::Subtract => Selection::from_mask(self.width, self.height, self.mask.iter().zip(&new.mask).map(|(a, b)| *a && !*b).collect()),
        }
    }

    /// The edge as the ants walk it: a pixel and the side that faces out (0 top, 1 right, 2 bottom, 3 left).
    pub fn edges(&self) -> &[(i32, i32, u8)] {
        &self.edges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_takes_both_corners_whichever_way_they_come() {
        let s = Selection::rectangle(10, 10, (5, 6), (2, 3));
        assert_eq!(s.count(), 4 * 4);
        assert!(s.contains(2, 3) && s.contains(5, 6) && !s.contains(6, 6));
        assert_eq!(s.bounds, Rect::new(2, 3, 6, 7));
    }

    #[test]
    fn an_ellipse_fits_its_rectangle_and_leaves_the_corners_out() {
        let s = Selection::ellipse(20, 20, (0, 0), (9, 9));
        assert!(s.contains(4, 4) && s.contains(5, 5) && s.contains(4, 0) && s.contains(0, 4));
        assert!(!s.contains(0, 0) && !s.contains(9, 9) && !s.contains(0, 9));
        assert_eq!(s.bounds, Rect::new(0, 0, 10, 10));
        assert_eq!(s, Selection::from_fn(20, 20, |x, y| s.contains(x, y)));
    }

    #[test]
    fn a_lasso_takes_what_it_encloses_with_its_edge() {
        let s = Selection::polygon(10, 10, &[(1, 1), (6, 1), (6, 6), (1, 6)]);
        assert_eq!(s.count(), 36);
        let t = Selection::polygon(10, 10, &[(1, 1), (7, 1), (1, 7)]);
        assert!(t.contains(1, 1) && t.contains(3, 3) && !t.contains(6, 6));
    }

    #[test]
    fn the_wand_takes_the_same_colour_joined_or_everywhere() {
        // Two blobs of colour 1 on a field of 0, apart from each other.
        let grid = |x: i32, y: i32| Some(u32::from((x < 2 && y < 2) || (x >= 6 && y >= 6)));
        let joined = Selection::wand(8, 8, (0, 0), true, grid);
        assert_eq!(joined.count(), 4);
        assert!(!joined.contains(6, 6));
        let all = Selection::wand(8, 8, (0, 0), false, grid);
        assert_eq!(all.count(), 8);
        let field = Selection::wand(8, 8, (4, 0), true, grid);
        assert_eq!(field.count(), 64 - 8);
        assert!(Selection::wand(8, 8, (-1, 0), true, grid).is_empty());
    }

    #[test]
    fn invert_and_join() {
        let a = Selection::rectangle(6, 6, (0, 0), (2, 2));
        let inv = a.invert();
        assert_eq!(inv.count(), 36 - 9);
        assert!(!inv.contains(1, 1) && inv.contains(3, 3));
        assert_eq!(inv.invert(), a);
        let b = Selection::rectangle(6, 6, (2, 2), (4, 4));
        assert_eq!(a.join(&b, Join::Add).count(), 9 + 9 - 1);
        assert_eq!(a.join(&b, Join::Subtract).count(), 8);
        assert_eq!(a.join(&b, Join::Replace), b);
    }

    #[test]
    fn the_ants_walk_only_the_edge() {
        let s = Selection::rectangle(8, 8, (2, 2), (4, 4));
        // A 3 by 3 square has a perimeter of 12 sides.
        assert_eq!(s.edges().len(), 12);
        assert!(s.edges().iter().all(|&(x, y, _)| !(x == 3 && y == 3)));
        assert!(Selection::empty(4, 4).edges().is_empty());
    }
}

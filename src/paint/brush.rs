//! Custom brushes: a piece of the picture picked up with the Brush Selector (or pasted, or loaded) that paints with
//! its own pixels. A brush keeps its colours, the shape it was picked up in, the colour that counts as see-through
//! and the handle that sits on the pointer. Everything here is plain data and functions; the editor decides when
//! they are used. Resizing and turning keep pixels as pixels (nearest neighbour only, as Deluxe Paint's do).

use super::format::Format;
use super::ilbm::{Ilbm, Item};
use super::page::{Ink, Page, Rect, Surface};
use super::palette::{Palette, Rgb};
use super::raster::{self, Pt};

/// How a custom brush paints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaintMode {
    /// The brush as picked up, its see-through colour leaving the picture alone.
    Matte,
    /// The brush's shape filled with the foreground (the background for the right button).
    #[default]
    Color,
    /// The brush as it is, nothing see-through: every pixel of its shape is replaced.
    Replace,
}

/// How the line, the curve and the unfilled shapes put brushes along their paths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spacing {
    #[default]
    Continuous,
    /// This many brushes along the whole path.
    Total(u32),
    /// A brush every this many pixels.
    Every(u32),
    /// A spray at every pixel, this many dots each.
    Airbrush(u32),
}

impl Spacing {
    /// The points of a path that get a brush (for an airbrush, all of them: the editor sprays at each).
    pub fn centres(self, path: &[Pt]) -> Vec<Pt> {
        match self {
            Spacing::Continuous | Spacing::Airbrush(_) => path.to_vec(),
            Spacing::Every(n) => path.iter().copied().step_by(n.max(1) as usize).collect(),
            Spacing::Total(n) => {
                if path.is_empty() {
                    return Vec::new();
                }
                let n = n.max(1) as usize;
                if n == 1 {
                    return vec![path[0]];
                }
                (0..n).map(|i| path[(i * (path.len() - 1) + (n - 1) / 2) / (n - 1)]).collect()
            }
        }
    }
}

/// A step of a small, fast random number generator (xorshift): the airbrush's own, so sprays can be tested.
pub fn next_random(state: &mut u64) -> u64 {
    if *state == 0 {
        *state = 0x9E37_79B9_7F4A_7C15;
    }
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// `dots` points scattered evenly over the disc of this radius (in pixels) about `centre`.
pub fn spray(centre: Pt, radius: i32, dots: u32, state: &mut u64) -> Vec<Pt> {
    let r = radius.max(0);
    let mut out = Vec::with_capacity(dots as usize);
    for _ in 0..dots {
        // Rejection: a point of the square, tried again until it is in the circle.
        for _ in 0..16 {
            let a = (next_random(state) % (2 * r as u64 + 1)) as i32 - r;
            let b = (next_random(state) % (2 * r as u64 + 1)) as i32 - r;
            if a * a + b * b <= r * r {
                out.push((centre.0 + a, centre.1 + b));
                break;
            }
        }
    }
    out
}

/// What is on the picture at each pixel, to pick brushes up from.
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub ink: Vec<Option<Ink>>,
}

impl Grid {
    /// The current layer's pixels, or (with `seen`) what is seen of all the layers.
    pub fn of(page: &Page, seen: bool) -> Grid {
        let (width, height) = (page.width, page.height);
        let mut ink = Vec::with_capacity(width * height);
        if seen {
            let flat = page.flatten();
            for i in 0..width * height {
                ink.push(if flat.alpha[i] == 0 {
                    None
                } else if flat.index.is_empty() {
                    Some(Ink::Rgb(flat.rgb[i]))
                } else {
                    Some(Ink::Index(flat.index[i]))
                });
            }
        } else {
            let layer = &page.layers[page.current];
            for y in 0..height as i32 {
                for x in 0..width as i32 {
                    ink.push(layer.ink_at(x, y));
                }
            }
        }
        // Picked up on a bitplane, the pixels are that plane's bits: a brush of 1s and 0s.
        if let Some(p) = page.plane.filter(|_| page.is_indexed()) {
            for i in ink.iter_mut().flatten() {
                if let Ink::Index(v) = i {
                    *v = (*v >> p) & 1;
                }
            }
        }
        Grid { width, height, ink }
    }

    pub fn at(&self, p: Pt) -> Option<Ink> {
        if p.0 < 0 || p.1 < 0 || p.0 >= self.width as i32 || p.1 >= self.height as i32 {
            None
        } else {
            self.ink[p.1 as usize * self.width + p.0 as usize]
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CBrush {
    pub width: i32,
    pub height: i32,
    /// The colour of each pixel, row by row (an index on a palette picture, a colour on the others).
    pub pix: Vec<Ink>,
    /// Which pixels are the brush's own, apart from the colour that counts as see-through (a polygon's inside).
    pub shape: Vec<bool>,
    /// The colour that Matte and Color leave out.
    pub transparent: Option<Ink>,
    /// The pixel that sits on the pointer.
    pub handle: Pt,
    /// The colours of a palette this brush brought from a file that aren't the picture's: Remap maps them across.
    pub palette: Option<Vec<Rgb>>,
}

impl CBrush {
    pub fn new(width: i32, height: i32, fill: Ink) -> CBrush {
        let (width, height) = (width.max(1), height.max(1));
        let n = (width * height) as usize;
        CBrush { width, height, pix: vec![fill; n], shape: vec![true; n], transparent: None, handle: ((width - 1) / 2, (height - 1) / 2), palette: None }
    }

    fn at(&self, x: i32, y: i32) -> usize {
        (y * self.width + x) as usize
    }

    fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    /// Whether the pixel paints in Matte and Color: in the shape and not the see-through colour.
    pub fn opaque(&self, x: i32, y: i32) -> bool {
        self.inside(x, y) && {
            let i = self.at(x, y);
            self.shape[i] && Some(self.pix[i]) != self.transparent
        }
    }

    /// The brush's pixels as the pixel set of a plain brush in this mode, for the cursor's box and the shapes.
    pub fn mask_brush(&self, mode: PaintMode) -> raster::Brush {
        let mut mask = Vec::with_capacity(self.pix.len());
        for y in 0..self.height {
            for x in 0..self.width {
                mask.push(if mode == PaintMode::Replace { self.shape[self.at(x, y)] } else { self.opaque(x, y) });
            }
        }
        raster::Brush { width: self.width, height: self.height, mask, handle: self.handle }
    }

    /// The pixels one copy paints with its handle at `at`, each in the colour it takes.
    pub fn stamp(&self, at: Pt, mode: PaintMode, ink: Ink) -> Vec<(Pt, Ink)> {
        let mut out = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                let i = self.at(x, y);
                if !self.shape[i] {
                    continue;
                }
                let colour = match mode {
                    PaintMode::Replace => self.pix[i],
                    PaintMode::Matte if self.opaque(x, y) => self.pix[i],
                    PaintMode::Color if self.opaque(x, y) => ink,
                    _ => continue,
                };
                out.push(((at.0 - self.handle.0 + x, at.1 - self.handle.1 + y), colour));
            }
        }
        out
    }

    /// Every copy at these centres, in order, as `stamp` gives each, joined: each pixel once in the colour of the last
    /// copy to paint it, grouped by colour. Worked out on a grid of the box the copies cover. None when that box is
    /// too large for a grid to be the cheaper way.
    pub fn stamp_many(&self, centres: &[Pt], mode: PaintMode, ink: Ink) -> Option<Vec<(Vec<Pt>, Ink)>> {
        let (&(fx, fy), rest) = centres.split_first()?;
        let (mut x0, mut y0, mut x1, mut y1) = (fx, fy, fx, fy);
        for &(x, y) in rest {
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        let (w, h) = ((x1 - x0 + self.width) as i64, (y1 - y0 + self.height) as i64);
        if self.width <= 0 || self.height <= 0 || w * h > 4_000_000 {
            return None;
        }
        let (w, h) = (w as usize, h as usize);
        let mut grid: Vec<Option<Ink>> = vec![None; w * h];
        for &(cx, cy) in centres {
            let (gx, gy) = ((cx - x0) as usize, (cy - y0) as usize);
            for y in 0..self.height {
                let row = &mut grid[(gy + y as usize) * w + gx..][..self.width as usize];
                for (x, cell) in row.iter_mut().enumerate() {
                    let i = self.at(x as i32, y);
                    if !self.shape[i] {
                        continue;
                    }
                    *cell = match mode {
                        PaintMode::Replace => Some(self.pix[i]),
                        PaintMode::Matte if self.opaque(x as i32, y) => Some(self.pix[i]),
                        PaintMode::Color if self.opaque(x as i32, y) => Some(ink),
                        _ => *cell,
                    };
                }
            }
        }
        let (ox, oy) = (x0 - self.handle.0, y0 - self.handle.1);
        let mut out: Vec<(Vec<Pt>, Ink)> = Vec::new();
        for (j, row) in grid.chunks_exact(w).enumerate() {
            for (i, cell) in row.iter().enumerate() {
                let Some(c) = *cell else { continue };
                let p = (ox + i as i32, oy + j as i32);
                match out.iter_mut().find(|(_, k)| *k == c) {
                    Some((points, _)) => points.push(p),
                    None => out.push((vec![p], c)),
                }
            }
        }
        Some(out)
    }

    /// The box the brush covers with its handle at `at`.
    pub fn rect_at(&self, at: Pt) -> Rect {
        let (x0, y0) = (at.0 - self.handle.0, at.1 - self.handle.1);
        Rect::new(x0, y0, x0 + self.width, y0 + self.height)
    }

    // ---------- Picking up ----------

    /// Takes the pixels of a rectangle (and, for a polygon, only those inside its corners) from the grid. The
    /// see-through colour is the background unless `auto` is on and the four corners (or a polygon's points) are all
    /// one colour. Gives none when nothing of the picture is in the rectangle.
    pub fn pick(grid: &Grid, rect: Rect, polygon: Option<&[Pt]>, background: Ink, auto: bool) -> Option<CBrush> {
        let r = rect.intersect(Rect::new(0, 0, grid.width as i32, grid.height as i32));
        if r.is_empty() {
            return None;
        }
        let inside_polygon = polygon.map(raster::polygon);
        let mut b = CBrush::new(r.width(), r.height(), background);
        for y in 0..b.height {
            for x in 0..b.width {
                let p = (r.x0 + x, r.y0 + y);
                let i = b.at(x, y);
                match grid.at(p) {
                    Some(ink) => b.pix[i] = ink,
                    None => b.shape[i] = false,
                }
                if let Some(s) = &inside_polygon
                    && s.fill.binary_search_by_key(&(p.1, p.0), |&(px, py)| (py, px)).is_err()
                {
                    b.shape[i] = false;
                }
            }
        }
        let corners: Vec<Option<Ink>> = match polygon {
            Some(points) => points.iter().map(|&p| grid.at(p)).collect(),
            None => [(rect.x0, rect.y0), (rect.x1 - 1, rect.y0), (rect.x0, rect.y1 - 1), (rect.x1 - 1, rect.y1 - 1)].into_iter().map(|p| grid.at(p)).collect(),
        };
        b.transparent = Some(match corners.first() {
            Some(Some(first)) if auto && corners.iter().all(|c| c == &Some(*first)) => *first,
            _ => background,
        });
        Some(b)
    }

    /// The pixels of a selection, from the grid.
    pub fn pick_selection(grid: &Grid, selection: &super::select::Selection, background: Ink) -> Option<CBrush> {
        let r = selection.bounds;
        let mut b = CBrush::pick(grid, r, None, background, false)?;
        for y in 0..b.height {
            for x in 0..b.width {
                let i = b.at(x, y);
                b.shape[i] &= selection.contains(r.x0 + x, r.y0 + y);
            }
        }
        Some(b)
    }

    // ---------- The operations of the Brush menu ----------

    fn rebuilt(&self, width: i32, height: i32, handle: Pt, fill: Ink, from: impl Fn(i32, i32) -> Option<(i32, i32)>) -> CBrush {
        let mut out = CBrush::new(width, height, fill);
        out.transparent = self.transparent;
        out.palette = self.palette.clone();
        out.handle = handle;
        for y in 0..height {
            for x in 0..width {
                let i = out.at(x, y);
                match from(x, y).filter(|&(sx, sy)| self.inside(sx, sy)) {
                    Some((sx, sy)) => {
                        out.pix[i] = self.pix[self.at(sx, sy)];
                        out.shape[i] = self.shape[self.at(sx, sy)];
                    }
                    None => out.shape[i] = false,
                }
            }
        }
        out
    }

    fn fill_ink(&self) -> Ink {
        self.transparent.unwrap_or(self.pix[0])
    }

    pub fn flip_x(&self) -> CBrush {
        let w = self.width;
        self.rebuilt(w, self.height, (w - 1 - self.handle.0, self.handle.1), self.fill_ink(), |x, y| Some((w - 1 - x, y)))
    }

    pub fn flip_y(&self) -> CBrush {
        let h = self.height;
        self.rebuilt(self.width, h, (self.handle.0, h - 1 - self.handle.1), self.fill_ink(), |x, y| Some((x, h - 1 - y)))
    }

    /// Turned a quarter, clockwise.
    pub fn rotate90(&self) -> CBrush {
        let h = self.height;
        self.rebuilt(self.height, self.width, (h - 1 - self.handle.1, self.handle.0), self.fill_ink(), |x, y| Some((y, h - 1 - x)))
    }

    /// The brush with its rows and columns swapped.
    fn transposed(&self) -> CBrush {
        self.rebuilt(self.height, self.width, (self.handle.1, self.handle.0), self.fill_ink(), |x, y| Some((y, x)))
    }

    /// Stretched or shrunk to a size, taking the nearest pixel.
    pub fn resize(&self, width: i32, height: i32) -> CBrush {
        let (nw, nh) = (width.clamp(1, 1000), height.clamp(1, 1000));
        let (w, h) = (self.width, self.height);
        let handle = ((((self.handle.0 as f32 + 0.5) * nw as f32 / w as f32).floor() as i32).clamp(0, nw - 1), (((self.handle.1 as f32 + 0.5) * nh as f32 / h as f32).floor() as i32).clamp(0, nh - 1));
        self.rebuilt(nw, nh, handle, self.fill_ink(), |x, y| Some((((x as f32 + 0.5) * w as f32 / nw as f32).floor() as i32, ((y as f32 + 0.5) * h as f32 / nh as f32).floor() as i32)))
    }

    pub fn halve(&self) -> CBrush {
        self.resize((self.width / 2).max(1), (self.height / 2).max(1))
    }

    pub fn double(&self) -> CBrush {
        self.resize(self.width * 2, self.height * 2)
    }

    pub fn double_wide(&self) -> CBrush {
        self.resize(self.width * 2, self.height)
    }

    pub fn double_high(&self) -> CBrush {
        self.resize(self.width, self.height * 2)
    }

    /// One pixel of `ink` all round the brush's own pixels (a diagonal neighbour counts).
    pub fn outline(&self, ink: Ink) -> CBrush {
        let (w, h) = (self.width, self.height);
        let mut out = self.rebuilt(w + 2, h + 2, (self.handle.0 + 1, self.handle.1 + 1), ink, |x, y| Some((x - 1, y - 1)));
        for y in 0..out.height {
            for x in 0..out.width {
                let i = out.at(x, y);
                if self.opaque(x - 1, y - 1) {
                    continue;
                }
                let near = (-1..=1).any(|dy| (-1..=1).any(|dx| (dx, dy) != (0, 0) && self.opaque(x - 1 + dx, y - 1 + dy)));
                if near {
                    out.pix[i] = ink;
                    out.shape[i] = true;
                    // A pixel that was the see-through colour is now solid.
                    if Some(ink) == out.transparent {
                        out.transparent = None;
                    }
                }
            }
        }
        out
    }

    /// The one-pixel edge taken off: every pixel with a neighbour that isn't the brush's own goes. The brush is cut
    /// down to what is left, so an outlined brush trimmed is the brush it was. Gives the same brush if it is all edge.
    pub fn trim(&self) -> CBrush {
        let keep = |x: i32, y: i32| self.opaque(x, y) && (-1..=1).all(|dy| (-1..=1).all(|dx| self.opaque(x + dx, y + dy)));
        let mut bounds = Rect::empty();
        for y in 0..self.height {
            for x in 0..self.width {
                if keep(x, y) || (self.shape[self.at(x, y)] && !self.opaque(x, y) && self.neighbours_kept(x, y, &keep)) {
                    bounds = bounds.union(Rect::new(x, y, x + 1, y + 1));
                }
            }
        }
        if bounds.is_empty() {
            return self.clone();
        }
        let handle = ((self.handle.0 - bounds.x0).clamp(0, bounds.width() - 1), (self.handle.1 - bounds.y0).clamp(0, bounds.height() - 1));
        let mut out = self.rebuilt(bounds.width(), bounds.height(), handle, self.fill_ink(), |x, y| Some((x + bounds.x0, y + bounds.y0)));
        for y in 0..out.height {
            for x in 0..out.width {
                let (sx, sy) = (x + bounds.x0, y + bounds.y0);
                if self.opaque(sx, sy) && !keep(sx, sy) {
                    let i = out.at(x, y);
                    out.shape[i] = false;
                }
            }
        }
        out
    }

    fn neighbours_kept(&self, x: i32, y: i32, keep: &impl Fn(i32, i32) -> bool) -> bool {
        (-1..=1).any(|dy| (-1..=1).any(|dx| keep(x + dx, y + dy)))
    }

    /// Mapped through a matrix about the handle: a pixel at (x, y) from the handle goes to (a x + b y, c x + d y).
    /// Each pixel of the result takes the nearest pixel of the brush, so pixels stay pixels.
    pub fn transform(&self, m: [f32; 4]) -> CBrush {
        let [a, b, c, d] = m;
        let det = a * d - b * c;
        if det.abs() < 1e-6 || !m.iter().all(|v| v.is_finite()) {
            return self.clone();
        }
        let (hx, hy) = (self.handle.0 as f32, self.handle.1 as f32);
        let corners = [(-hx - 0.5, -hy - 0.5), (self.width as f32 - hx - 0.5, -hy - 0.5), (-hx - 0.5, self.height as f32 - hy - 0.5), (self.width as f32 - hx - 0.5, self.height as f32 - hy - 0.5)];
        let moved: Vec<(f32, f32)> = corners.iter().map(|&(x, y)| (a * x + b * y, c * x + d * y)).collect();
        let lo = |f: fn(&(f32, f32)) -> f32| moved.iter().map(f).fold(f32::INFINITY, f32::min);
        let hi = |f: fn(&(f32, f32)) -> f32| moved.iter().map(f).fold(f32::NEG_INFINITY, f32::max);
        let (u0, u1) = ((lo(|p| p.0) - 1e-3).ceil() as i32, (hi(|p| p.0) - 1e-3).ceil() as i32);
        let (v0, v1) = ((lo(|p| p.1) - 1e-3).ceil() as i32, (hi(|p| p.1) - 1e-3).ceil() as i32);
        let (nw, nh) = ((u1 - u0).clamp(1, 2000), (v1 - v0).clamp(1, 2000));
        let (hx_i, hy_i) = (self.handle.0, self.handle.1);
        self.rebuilt(nw, nh, ((-u0).clamp(0, nw - 1), (-v0).clamp(0, nh - 1)), self.fill_ink(), |x, y| {
            let (u, v) = ((u0 + x) as f32, (v0 + y) as f32);
            let (sx, sy) = ((d * u - b * v) / det, (-c * u + a * v) / det);
            Some(((sx + 0.5 + 1e-3).floor() as i32 + hx_i, (sy + 0.5 + 1e-3).floor() as i32 + hy_i))
        })
    }

    /// Turned any angle, clockwise, about the handle.
    pub fn rotate(&self, degrees: f32) -> CBrush {
        let (s, c) = degrees.to_radians().sin_cos();
        self.transform([c, -s, s, c])
    }

    /// Slid sideways a part of a pixel for each row down from the handle's.
    pub fn shear(&self, per_row: f32) -> CBrush {
        self.transform([1.0, per_row, 0.0, 1.0])
    }

    /// Bent along its width: the columns move up or down by up to `amount` pixels, the most at `peak` (0 to 1) along.
    pub fn bend_columns(&self, amount: i32, peak: f32) -> CBrush {
        let w = self.width;
        let p = peak.clamp(0.05, 0.95);
        let shift = |x: i32| -> i32 {
            let t = if w > 1 { x as f32 / (w - 1) as f32 } else { 0.5 };
            let k = if t <= p { t / p } else { (1.0 - t) / (1.0 - p) };
            (amount as f32 * k).round() as i32
        };
        let shifts: Vec<i32> = (0..w).map(shift).collect();
        let lo = shifts.iter().copied().min().unwrap_or(0).min(0);
        let hi = shifts.iter().copied().max().unwrap_or(0).max(0);
        let handle = (self.handle.0, self.handle.1 + shifts[self.handle.0 as usize] - lo);
        self.rebuilt(w, self.height + hi - lo, handle, self.fill_ink(), |x, y| Some((x, y - shifts[x as usize] + lo)))
    }

    /// Bent along its height: the rows move left or right.
    pub fn bend_rows(&self, amount: i32, peak: f32) -> CBrush {
        self.transposed().bend_columns(amount, peak).transposed()
    }

    // ---------- The handle ----------

    pub fn handle_centre(&mut self) {
        self.handle = ((self.width - 1) / 2, (self.height - 1) / 2);
    }

    /// The handle at a corner: 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    pub fn handle_corner(&mut self, corner: u8) {
        self.handle = (if corner & 1 == 0 { 0 } else { self.width - 1 }, if corner & 2 == 0 { 0 } else { self.height - 1 });
    }

    pub fn handle_place(&mut self, at: Pt) {
        self.handle = (at.0.clamp(0, self.width - 1), at.1.clamp(0, self.height - 1));
    }

    // ---------- Colours ----------

    /// Every pixel of colour `from` takes colour `to`.
    pub fn recolour(&mut self, from: Ink, to: Ink) {
        for p in &mut self.pix {
            if *p == from {
                *p = to;
            }
        }
        if self.transparent == Some(from) {
            self.transparent = Some(to);
        }
    }

    /// Two colours change places.
    pub fn exchange(&mut self, a: Ink, b: Ink) {
        let swap = |p: &mut Ink| {
            if *p == a {
                *p = b;
            } else if *p == b {
                *p = a;
            }
        };
        self.pix.iter_mut().for_each(swap);
        if let Some(t) = &mut self.transparent {
            swap(t);
        }
    }

    /// Maps the colours of the palette the brush came with to the nearest of the picture's.
    pub fn remap(&mut self, to: &Palette) {
        let Some(own) = self.palette.take() else { return };
        let map = |ink: Ink| match ink {
            Ink::Index(i) => Ink::Index(own.get(usize::from(i)).map_or(i, |&c| to.nearest(c))),
            other => other,
        };
        self.pix.iter_mut().for_each(|p| *p = map(*p));
        self.transparent = self.transparent.map(map);
    }

    // ---------- Pictures ----------

    /// Red, green, blue and alpha for each pixel: those the brush paints are solid.
    pub fn to_rgba(&self, palette: &Palette) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pix.len() * 4);
        for y in 0..self.height {
            for x in 0..self.width {
                let c = match self.pix[self.at(x, y)] {
                    Ink::Rgb(c) => c,
                    Ink::Index(i) => match &self.palette {
                        Some(own) => own.get(usize::from(i)).copied().unwrap_or([0, 0, 0]),
                        None => palette.get(i),
                    },
                };
                out.extend_from_slice(&[c[0], c[1], c[2], if self.opaque(x, y) { 255 } else { 0 }]);
            }
        }
        out
    }

    /// A brush from a picture's colours, each taking the page's nearest colour; pixels less than half solid are
    /// left out of the shape.
    pub fn from_rgba(width: usize, height: usize, rgba: &[u8], page: &Page) -> Option<CBrush> {
        if width == 0 || height == 0 || rgba.len() < width * height * 4 {
            return None;
        }
        let fill = page.resolve(Ink::Index(0))?;
        let mut b = CBrush::new(width as i32, height as i32, fill);
        let mut matcher = super::palette::Matcher::new(&page.palette);
        for i in 0..width * height {
            let px = &rgba[i * 4..i * 4 + 4];
            if px[3] < 128 {
                b.shape[i] = false;
                continue;
            }
            let c = [px[0], px[1], px[2]];
            b.pix[i] = if page.is_indexed() { Ink::Index(matcher.index(c)) } else { Ink::Rgb(c) };
        }
        Some(b)
    }

    pub fn to_png(&self, palette: &Palette) -> Result<Vec<u8>, String> {
        super::files::rgba_png(self.width as usize, self.height as usize, &self.to_rgba(palette))
    }

    pub fn from_png(bytes: &[u8], page: &Page) -> Result<CBrush, String> {
        let (w, h, rgba) = super::files::decode_rgba(bytes)?;
        CBrush::from_rgba(w, h, &rgba, page).ok_or_else(|| crate::i18n::tr("This picture has nothing in it to use as a brush.").to_string())
    }

    /// The brush as a small picture of the page's kind, for saving: pixels outside the shape or the see-through colour
    /// are the page's transparent colour, or a layer mask when there is none.
    pub fn to_page(&self, like: &Page) -> Page {
        let mut format = Format::custom(self.width as usize, self.height as usize, like.palette.len().clamp(2, 256));
        format.kind = like.format.kind;
        format.depth = like.format.depth;
        format.aspect = like.format.aspect;
        format.palette = like.format.palette.clone();
        let mut page = Page::new(format);
        page.palette = like.palette.clone();
        if let Some(own) = &self.palette {
            let n = own.len().min(page.palette.colours.len());
            page.palette.colours[..n].copy_from_slice(&own[..n]);
        }
        page.palette.ranges.clear();
        page.palette.transparent = match self.transparent {
            Some(Ink::Index(t)) if like.is_indexed() => Some(t),
            _ => None,
        };
        let see_through = page.palette.transparent;
        let layer = &mut page.layers[0];
        let mut mask = Vec::with_capacity(self.pix.len());
        for y in 0..self.height {
            for x in 0..self.width {
                let i = self.at(x, y);
                // With a see-through colour the shape is baked into it; without, the layer's mask keeps the shape.
                let hole = !self.shape[i];
                match (&mut layer.surface, self.pix[i]) {
                    (Surface::Indexed(v), Ink::Index(c)) => v[i] = if hole { see_through.unwrap_or(c) } else { c },
                    (Surface::Rgb(v), Ink::Rgb(c)) => v[i] = c,
                    _ => {}
                }
                mask.push(if hole && see_through.is_none() { 0 } else { 255 });
            }
        }
        layer.mask = mask;
        // A HAM picture is its values, which these colours have to be made into.
        if page.ham_bits().is_some() && !page.ham_values_mode() {
            page.ham_encode_fresh(&super::ham_encode::Options::best());
        }
        page
    }

    /// The brush as an IFF brush file (`.bbm`): the picture with its see-through colour and its handle in GRAB.
    pub fn to_iff(&self, like: &Page) -> Result<Vec<u8>, String> {
        let page = self.to_page(like);
        let mut file = Ilbm::from_page(&page, None)?;
        file.grab = Some((self.handle.0 as i16, self.handle.1 as i16));
        if !file.items.contains(&Item::Grab) {
            let at = file.items.iter().position(|i| *i == Item::Body).unwrap_or(file.items.len());
            file.items.insert(at, Item::Grab);
        }
        Ok(file.write())
    }

    /// A brush from an IFF file (a brush or any picture), keeping its handle and see-through colour. If its palette
    /// isn't the picture's it keeps its own until Remap.
    pub fn from_iff(bytes: &[u8], like: &Page) -> Result<CBrush, String> {
        let file = Ilbm::read(bytes)?;
        let loaded = file.to_page()?;
        let layer = &loaded.layers[0];
        let (w, h) = (loaded.width as i32, loaded.height as i32);
        let mut b = CBrush::new(w, h, Ink::Index(0));
        for i in 0..(w * h) as usize {
            b.pix[i] = match &layer.surface {
                Surface::Indexed(v) => Ink::Index(v[i]),
                Surface::Rgb(v) => Ink::Rgb(v[i]),
            };
            b.shape[i] = layer.mask[i] > 0;
        }
        if !like.is_indexed() {
            // A palette brush into a picture of colours: each pixel takes its colour.
            for p in &mut b.pix {
                if let Ink::Index(i) = *p {
                    *p = Ink::Rgb(loaded.palette.get(i));
                }
            }
        } else if like.is_indexed() && loaded.is_indexed() {
            let same = loaded.palette.colours.iter().zip(&like.palette.colours).all(|(a, b)| a == b);
            if !same || loaded.palette.len() > like.palette.len() {
                b.palette = Some(loaded.palette.colours.clone());
            }
        } else {
            // A picture of colours into a palette picture: the nearest colours.
            let mut matcher = super::palette::Matcher::new(&like.palette);
            for p in &mut b.pix {
                if let Ink::Rgb(c) = *p {
                    *p = Ink::Index(matcher.index(c));
                }
            }
        }
        b.transparent = loaded.palette.transparent.filter(|_| loaded.is_indexed() && like.is_indexed()).map(Ink::Index);
        b.handle = match file.grab {
            Some((x, y)) if i32::from(x) >= 0 && i32::from(y) >= 0 && i32::from(x) < w && i32::from(y) < h => (i32::from(x), i32::from(y)),
            _ => ((w - 1) / 2, (h - 1) / 2),
        };
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;
    use crate::paint::format::Format;

    fn page() -> Page {
        new_page(Format::custom(32, 24, 16))
    }

    /// A 4 by 3 brush that isn't symmetrical either way: its colours say which pixel is which.
    fn brush() -> CBrush {
        let mut b = CBrush::new(4, 3, Ink::Index(0));
        for (i, p) in b.pix.iter_mut().enumerate() {
            *p = Ink::Index(i as u8 + 1);
        }
        b.transparent = Some(Ink::Index(0));
        b.handle = (1, 2);
        b
    }

    #[test]
    fn flipping_twice_and_turning_four_times_are_the_identity() {
        let b = brush();
        assert_eq!(b.flip_x().flip_x(), b);
        assert_eq!(b.flip_y().flip_y(), b);
        assert_eq!(b.rotate90().rotate90().rotate90().rotate90(), b);
        assert_ne!(b.flip_x(), b);
    }

    #[test]
    fn a_flip_moves_the_pixels_and_the_handle() {
        let f = brush().flip_x();
        assert_eq!(f.pix[0], Ink::Index(4));
        assert_eq!(f.pix[3], Ink::Index(1));
        assert_eq!(f.handle, (2, 2));
        let g = brush().flip_y();
        assert_eq!(g.pix[0], Ink::Index(9));
        assert_eq!(g.handle, (1, 0));
    }

    #[test]
    fn a_quarter_turn_goes_clockwise() {
        let r = brush().rotate90();
        assert_eq!((r.width, r.height), (3, 4));
        // The top left pixel (1) goes to the top right; the top right (4) to the bottom right.
        assert_eq!(r.pix[2], Ink::Index(1));
        assert_eq!(r.pix[3 * 3 + 2], Ink::Index(4));
        assert_eq!(r.pix[0], Ink::Index(9));
        // The handle was the bottom row's second pixel; it is now the left column's second from the top.
        assert_eq!(r.handle, (0, 1));
    }

    #[test]
    fn halving_then_doubling_keeps_the_size_and_double_does_the_axes() {
        let b = CBrush::new(8, 6, Ink::Index(3));
        let h = b.halve();
        assert_eq!((h.width, h.height), (4, 3));
        assert_eq!(h.double().width, 8);
        assert_eq!(h.double().height, 6);
        let w = b.double_wide();
        assert_eq!((w.width, w.height), (16, 6));
        let t = b.double_high();
        assert_eq!((t.width, t.height), (8, 12));
        // Doubled, every pixel is four of itself.
        let d = brush().double();
        assert_eq!(d.pix[0], d.pix[1]);
        assert_eq!(d.pix[0], d.pix[8]);
        assert_eq!(d.pix[2], Ink::Index(2));
    }

    #[test]
    fn outline_adds_a_ring_and_trim_takes_it_off_again() {
        let mut b = CBrush::new(4, 3, Ink::Index(5));
        b.transparent = Some(Ink::Index(0));
        let o = b.outline(Ink::Index(9));
        assert_eq!((o.width, o.height), (6, 5));
        assert_eq!(o.pix[0], Ink::Index(9), "the corner is in the ring");
        assert_eq!(o.pix[o.width as usize + 1], Ink::Index(5));
        assert_eq!(o.handle, (b.handle.0 + 1, b.handle.1 + 1));
        assert_eq!(o.trim(), b, "trim undoes outline on a solid brush");
        // A round brush's outline is a ring round the round shape.
        let round = CBrush { shape: raster::Brush::round(5).mask, ..CBrush::new(5, 5, Ink::Index(4)) };
        let ringed = round.outline(Ink::Index(7));
        assert!(ringed.opaque(0, 2) && ringed.opaque(2, 0) && !ringed.opaque(0, 0));
        assert_eq!(ringed.trim().shape, round.shape);
    }

    #[test]
    fn trim_does_not_destroy_a_brush_that_is_all_edge() {
        let b = CBrush::new(2, 2, Ink::Index(1));
        assert_eq!(b.trim(), b);
    }

    #[test]
    fn matte_leaves_the_see_through_colour_and_color_paints_the_foreground_and_replace_everything() {
        let mut b = CBrush::new(2, 1, Ink::Index(5));
        b.pix[1] = Ink::Index(0);
        b.transparent = Some(Ink::Index(0));
        b.handle = (0, 0);
        let fg = Ink::Index(9);
        assert_eq!(b.stamp((3, 4), PaintMode::Matte, fg), vec![((3, 4), Ink::Index(5))]);
        assert_eq!(b.stamp((3, 4), PaintMode::Color, fg), vec![((3, 4), fg)]);
        assert_eq!(b.stamp((3, 4), PaintMode::Replace, fg), vec![((3, 4), Ink::Index(5)), ((4, 4), Ink::Index(0))]);
    }

    #[test]
    fn the_handle_decides_where_the_brush_sits() {
        let mut b = CBrush::new(3, 3, Ink::Index(1));
        b.handle_corner(3);
        assert_eq!(b.rect_at((10, 10)), Rect::new(8, 8, 11, 11));
        b.handle_corner(0);
        assert_eq!(b.rect_at((10, 10)), Rect::new(10, 10, 13, 13));
        b.handle_centre();
        assert_eq!(b.handle, (1, 1));
        b.handle_place((9, -4));
        assert_eq!(b.handle, (2, 0));
    }

    #[test]
    fn rotating_by_nothing_is_the_identity_and_by_ninety_is_the_quarter_turn() {
        let b = brush();
        assert_eq!(b.rotate(0.0), b);
        let mut sq = CBrush::new(3, 3, Ink::Index(1));
        for (i, p) in sq.pix.iter_mut().enumerate() {
            *p = Ink::Index(i as u8 + 1);
        }
        sq.handle = (1, 1);
        assert_eq!(sq.rotate(90.0).pix, sq.rotate90().pix);
        assert_eq!(sq.rotate(180.0).pix, sq.flip_x().flip_y().pix);
    }

    #[test]
    fn a_brush_turned_forty_five_degrees_grows_and_keeps_the_pixels_whole() {
        let b = CBrush::new(5, 5, Ink::Index(2));
        let r = b.rotate(45.0);
        assert!(r.width >= 7 && r.height >= 7);
        assert!(r.pix.iter().zip(&r.shape).all(|(p, s)| !*s || *p == Ink::Index(2)), "only the brush's own colour");
        assert!(r.opaque(r.handle.0, r.handle.1));
        assert!(!r.shape[0], "the corner is empty");
    }

    #[test]
    fn scaling_by_a_matrix_doubles_and_shear_slides_rows() {
        let b = brush();
        assert_eq!(b.transform([2.0, 0.0, 0.0, 2.0]).pix, b.double().pix);
        let s = CBrush::new(3, 4, Ink::Index(1)).shear(1.0);
        assert!(s.width >= 6);
        let first = |y: i32| (0..s.width).find(|&x| s.opaque(x, y)).unwrap();
        assert_eq!(first(s.height - 1) - first(0), 3, "three rows down, three pixels along");
    }

    #[test]
    fn bending_moves_the_middle_columns_and_keeps_the_ends() {
        let b = CBrush::new(9, 3, Ink::Index(1));
        let bent = b.bend_columns(4, 0.5);
        assert_eq!((bent.width, bent.height), (9, 7));
        assert!(bent.opaque(0, 0) && !bent.opaque(0, 3), "the left end stays at the top");
        assert!(bent.opaque(4, 4) && !bent.opaque(4, 0), "the middle is four down");
        let sideways = b.bend_rows(2, 0.5);
        assert_eq!((sideways.width, sideways.height), (11, 3));
    }

    #[test]
    fn spacing_picks_the_stamps_along_a_path() {
        let path: Vec<Pt> = (0..11).map(|x| (x, 0)).collect();
        assert_eq!(Spacing::Continuous.centres(&path).len(), 11);
        assert_eq!(Spacing::Every(5).centres(&path), vec![(0, 0), (5, 0), (10, 0)]);
        let t = Spacing::Total(3).centres(&path);
        assert_eq!(t, vec![(0, 0), (5, 0), (10, 0)]);
        assert_eq!(Spacing::Total(1).centres(&path), vec![(0, 0)]);
        assert!(Spacing::Every(3).centres(&[]).is_empty());
    }

    #[test]
    fn a_spray_stays_in_its_circle_and_is_the_same_for_the_same_seed() {
        let (mut a, mut b) = (7u64, 7u64);
        let dots = spray((20, 20), 6, 300, &mut a);
        assert_eq!(dots, spray((20, 20), 6, 300, &mut b));
        assert_eq!(dots.len(), 300);
        assert!(dots.iter().all(|&(x, y)| (x - 20).pow(2) + (y - 20).pow(2) <= 36));
        let reach: std::collections::BTreeSet<Pt> = dots.into_iter().collect();
        assert!(reach.len() > 40, "spread over the circle, not in one place");
    }

    #[test]
    fn picking_up_takes_the_rectangle_and_the_background_is_see_through() {
        let mut p = page();
        p.stroke("t", |p| {
            p.plot_all(&[(3, 3), (4, 3), (3, 4)], Ink::Index(5));
        });
        let grid = Grid::of(&p, false);
        let b = CBrush::pick(&grid, Rect::new(3, 3, 6, 5), None, Ink::Index(0), false).unwrap();
        assert_eq!((b.width, b.height), (3, 2));
        assert_eq!(b.pix[0], Ink::Index(5));
        assert_eq!(b.transparent, Some(Ink::Index(0)));
        assert_eq!(b.handle, (1, 0));
        assert!(CBrush::pick(&grid, Rect::new(100, 100, 110, 110), None, Ink::Index(0), false).is_none());
    }

    #[test]
    fn auto_transparency_takes_the_corner_colour_when_all_four_agree() {
        let mut p = page();
        p.stroke("t", |p| {
            p.plot_all(&(0..4).flat_map(|y| (0..4).map(move |x| (x, y))).collect::<Vec<_>>(), Ink::Index(7));
            p.plot_all(&[(1, 1), (2, 2)], Ink::Index(3));
        });
        let grid = Grid::of(&p, false);
        let r = Rect::new(0, 0, 4, 4);
        let on = CBrush::pick(&grid, r, None, Ink::Index(0), true).unwrap();
        assert_eq!(on.transparent, Some(Ink::Index(7)));
        let off = CBrush::pick(&grid, r, None, Ink::Index(0), false).unwrap();
        assert_eq!(off.transparent, Some(Ink::Index(0)));
        // The corners differ: the background is used even with auto on.
        let mixed = CBrush::pick(&grid, Rect::new(2, 2, 6, 6), None, Ink::Index(0), true).unwrap();
        assert_eq!(mixed.transparent, Some(Ink::Index(0)));
    }

    #[test]
    fn a_polygon_keeps_only_its_inside() {
        let p = page();
        let grid = Grid::of(&p, false);
        let tri = [(0, 0), (8, 0), (0, 8)];
        let b = CBrush::pick(&grid, Rect::new(0, 0, 9, 9), Some(&tri), Ink::Index(0), false).unwrap();
        assert!(b.shape[0] && !b.shape[8 * 9 + 8]);
        assert_eq!((b.width, b.height), (9, 9));
    }

    #[test]
    fn colours_swap_and_the_see_through_colour_follows() {
        let mut b = brush();
        b.exchange(Ink::Index(0), Ink::Index(1));
        assert_eq!(b.transparent, Some(Ink::Index(1)));
        assert_eq!(b.pix[0], Ink::Index(0));
        b.recolour(Ink::Index(0), Ink::Index(2));
        assert_eq!(b.pix[0], Ink::Index(2));
    }

    #[test]
    fn remap_sends_a_brushs_own_colours_to_the_nearest_of_the_pictures() {
        let p = page();
        let mut b = CBrush::new(1, 1, Ink::Index(0));
        let target = p.palette.get(5);
        b.palette = Some(vec![target, [1, 2, 3]]);
        b.remap(&p.palette);
        assert_eq!(b.pix[0], Ink::Index(5));
        assert!(b.palette.is_none());
    }

    #[test]
    fn rgba_and_png_round_trip_through_the_palette() {
        let p = page();
        let mut b = CBrush::new(3, 2, Ink::Index(4));
        b.pix[1] = Ink::Index(9);
        b.shape[2] = false;
        let rgba = b.to_rgba(&p.palette);
        assert_eq!(rgba.len(), 3 * 2 * 4);
        assert_eq!(rgba[3], 255);
        assert_eq!(rgba[2 * 4 + 3], 0, "outside the shape is clear");
        let back = CBrush::from_rgba(3, 2, &rgba, &p).unwrap();
        assert_eq!(back.pix[0], Ink::Index(4));
        assert_eq!(back.pix[1], Ink::Index(9));
        assert!(!back.shape[2]);
        let png = b.to_png(&p.palette).unwrap();
        let again = CBrush::from_png(&png, &p).unwrap();
        assert_eq!(again.pix[..2], back.pix[..2]);
        assert_eq!(again.shape, back.shape);
    }

    #[test]
    fn an_iff_brush_keeps_its_handle_and_see_through_colour() {
        let p = page();
        let mut b = CBrush::new(5, 4, Ink::Index(6));
        b.pix[7] = Ink::Index(11);
        b.pix[0] = Ink::Index(2);
        b.transparent = Some(Ink::Index(2));
        b.handle = (3, 1);
        let bytes = b.to_iff(&p).unwrap();
        assert_eq!(&bytes[..4], b"FORM");
        let back = CBrush::from_iff(&bytes, &p).unwrap();
        assert_eq!(back.handle, (3, 1));
        assert_eq!(back.transparent, Some(Ink::Index(2)));
        assert_eq!(back.pix, b.pix);
        assert!(back.palette.is_none(), "the same palette needs no remap");
    }

    #[test]
    fn an_iff_brush_with_a_shape_and_no_see_through_colour_keeps_its_shape_as_a_mask() {
        let p = page();
        let mut b = CBrush::new(4, 4, Ink::Index(6));
        b.shape = raster::Brush::round(4).mask;
        b.transparent = None;
        let bytes = b.to_iff(&p).unwrap();
        let back = CBrush::from_iff(&bytes, &p).unwrap();
        assert_eq!(back.shape, b.shape);
        assert_eq!(back.transparent, None);
    }

    #[test]
    fn an_iff_brush_of_another_palette_keeps_it_until_remap() {
        let p = page();
        let mut other = page();
        other.palette.set(3, [1, 2, 250]);
        let mut b = CBrush::new(2, 2, Ink::Index(3));
        b.transparent = Some(Ink::Index(0));
        let bytes = b.to_iff(&other).unwrap();
        let mut back = CBrush::from_iff(&bytes, &p).unwrap();
        assert_eq!(back.palette.as_ref().map(|c| c[3]), Some([1, 2, 250]));
        back.remap(&p.palette);
        assert_eq!(back.pix[0], Ink::Index(p.palette.nearest([1, 2, 250])));
    }
}

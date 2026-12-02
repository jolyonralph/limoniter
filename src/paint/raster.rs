//! Drawing, as sets of pixels. Every function here takes points in the picture's own coordinates and gives back the
//! pixels a shape covers, so it can be tested exactly and the page decides what each one may paint (layer locks,
//! the format's limits). Shapes are outline and fill apart, so filled, outlined and both are one choice for the
//! caller; brushes are stamped along paths with a spacing.

use std::collections::BTreeSet;

pub type Pt = (i32, i32);

/// How a shape is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Outline,
    Filled,
    /// The fill in one colour and the outline in another (Deluxe Paint's Alt-click).
    Both,
}

/// A closed shape's pixels: its edge, and all it covers (the edge included, so the two never leave a gap).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub outline: Vec<Pt>,
    pub fill: Vec<Pt>,
}

impl Shape {
    /// What to paint first, then what to paint over it: for `Both` the fill and then the outline.
    pub fn layers(&self, style: Style) -> Vec<&[Pt]> {
        match style {
            Style::Outline => vec![&self.outline],
            Style::Filled => vec![&self.fill],
            Style::Both => vec![&self.fill, &self.outline],
        }
    }
}

fn sorted(set: BTreeSet<Pt>) -> Vec<Pt> {
    let mut v: Vec<Pt> = set.into_iter().collect();
    v.sort_by_key(|&(x, y)| (y, x));
    v
}

fn unique(points: impl IntoIterator<Item = Pt>) -> Vec<Pt> {
    sorted(points.into_iter().collect())
}

pub fn dot(p: Pt) -> Vec<Pt> {
    vec![p]
}

/// A line, Bresenham's way, from the first point to the last in order.
pub fn line(a: Pt, b: Pt) -> Vec<Pt> {
    crate::screen_designer::line_points(a, b)
}

/// The lines joining the points one after another, in order, with no point twice running.
pub fn polyline(points: &[Pt], closed: bool) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::new();
    let mut add = |segment: Vec<Pt>| {
        for p in segment {
            if out.last() != Some(&p) {
                out.push(p);
            }
        }
    };
    match points {
        [] => {}
        [only] => add(vec![*only]),
        _ => {
            for pair in points.windows(2) {
                add(line(pair[0], pair[1]));
            }
            if closed {
                add(line(points[points.len() - 1], points[0]));
            }
        }
    }
    out
}

fn bezier(control: &[(f64, f64)]) -> Vec<Pt> {
    let hull: f64 = control.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum();
    let steps = ((hull * 2.0).ceil() as usize).max(2);
    let mut points = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let mut work = control.to_vec();
        while work.len() > 1 {
            work = work.windows(2).map(|w| (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)).collect();
        }
        points.push((work[0].0.round() as i32, work[0].1.round() as i32));
    }
    polyline(&points, false)
}

fn f((x, y): Pt) -> (f64, f64) {
    (f64::from(x), f64::from(y))
}

/// A curve from `a` to `b` bent towards `bend`, as Deluxe Paint's curve is drawn: in order from `a` to `b`.
pub fn curve(a: Pt, bend: Pt, b: Pt) -> Vec<Pt> {
    bezier(&[f(a), f(bend), f(b)])
}

/// A curve from `a` to `b` pulled by two points.
pub fn cubic_curve(a: Pt, c1: Pt, c2: Pt, b: Pt) -> Vec<Pt> {
    bezier(&[f(a), f(c1), f(c2), f(b)])
}

/// A rectangle with these opposite corners.
pub fn rectangle(a: Pt, b: Pt) -> Shape {
    let (l, r, t, bt) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
    let outline = polyline(&[(l, t), (r, t), (r, bt), (l, bt)], true);
    let fill = (t..=bt).flat_map(|y| (l..=r).map(move |x| (x, y))).collect();
    Shape { outline: unique(outline), fill }
}

/// A circle of this radius about `centre`.
pub fn circle(centre: Pt, radius: i32) -> Shape {
    ellipse(centre, radius, radius, 0.0)
}

/// An ellipse about `centre` with these radii, turned by `degrees` (clockwise on the screen). Straight ones come out
/// the same on every side; turned ones are traced and filled as a polygon.
pub fn ellipse(centre: Pt, rx: i32, ry: i32, degrees: f32) -> Shape {
    let (rx, ry) = (rx.abs(), ry.abs());
    let turn = degrees.rem_euclid(180.0);
    let (rx, ry, turn) = if turn == 90.0 { (ry, rx, 0.0) } else { (rx, ry, turn) };
    if turn == 0.0 {
        let outline: BTreeSet<Pt> = crate::screen_designer::ellipse_points(centre, rx, ry).into_iter().collect();
        let mut fill = outline.clone();
        for (y, a, b) in crate::next_painter::ellipse_rows(centre, rx, ry) {
            fill.extend((a..=b).map(|x| (x, y)));
        }
        return Shape { outline: sorted(outline), fill: sorted(fill) };
    }
    let (sin, cos) = f64::from(turn).to_radians().sin_cos();
    let n = ((f64::from(rx + ry) * 8.0).ceil() as usize).max(16);
    let corners: Vec<Pt> = (0..n)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / n as f64;
            let (u, v) = (f64::from(rx) * t.cos(), f64::from(ry) * t.sin());
            (centre.0 + (u * cos - v * sin).round() as i32, centre.1 + (u * sin + v * cos).round() as i32)
        })
        .collect();
    polygon(&corners)
}

/// A closed polygon: its edges, and what they enclose by the even-odd rule (so a concave one is filled right). A
/// pixel is inside when its middle is, and the edges are always in.
pub fn polygon(corners: &[Pt]) -> Shape {
    let outline = unique(polyline(corners, true));
    let mut fill: BTreeSet<Pt> = outline.iter().copied().collect();
    if corners.len() >= 3 {
        let (top, bottom) = (corners.iter().map(|p| p.1).min().unwrap_or(0), corners.iter().map(|p| p.1).max().unwrap_or(0));
        for y in top..=bottom {
            // Where each edge that crosses this row is, as a fraction.
            let mut crossings: Vec<(f64, i64, i64)> = Vec::new();
            for i in 0..corners.len() {
                let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
                if p.1 == q.1 {
                    continue;
                }
                let (lo, hi) = if p.1 < q.1 { (p, q) } else { (q, p) };
                if y >= lo.1 && y < hi.1 {
                    let den = i64::from(hi.1 - lo.1);
                    let num = i64::from(lo.0) * den + i64::from(y - lo.1) * i64::from(hi.0 - lo.0);
                    crossings.push((num as f64 / den as f64, num, den));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in crossings.chunks(2).filter(|c| c.len() == 2) {
                let first = ceil_div(pair[0].1, pair[0].2);
                let last = pair[1].1.div_euclid(pair[1].2);
                fill.extend((first..=last).map(|x| (x as i32, y)));
            }
        }
    }
    Shape { outline, fill: sorted(fill) }
}

fn ceil_div(a: i64, b: i64) -> i64 {
    -((-a).div_euclid(b))
}

/// The pixels joined to `start` (up, down, left and right) for which `inside` is true, within the picture.
/// Nothing when the start isn't inside. In order, row by row.
pub fn flood(width: i32, height: i32, start: Pt, inside: impl Fn(i32, i32) -> bool) -> Vec<Pt> {
    if start.0 < 0 || start.1 < 0 || start.0 >= width || start.1 >= height || !inside(start.0, start.1) {
        return Vec::new();
    }
    let mut seen = vec![false; (width * height) as usize];
    let mut stack = vec![start];
    let mut out = Vec::new();
    while let Some((x, y)) = stack.pop() {
        if seen[(y * width + x) as usize] || !inside(x, y) {
            continue;
        }
        // Take the whole run along this row.
        let (mut l, mut r) = (x, x);
        while l > 0 && !seen[(y * width + l - 1) as usize] && inside(l - 1, y) {
            l -= 1;
        }
        while r < width - 1 && !seen[(y * width + r + 1) as usize] && inside(r + 1, y) {
            r += 1;
        }
        for xx in l..=r {
            seen[(y * width + xx) as usize] = true;
            out.push((xx, y));
        }
        for ny in [y - 1, y + 1] {
            if ny >= 0 && ny < height {
                for xx in l..=r {
                    if !seen[(ny * width + xx) as usize] && inside(xx, ny) {
                        stack.push((xx, ny));
                    }
                }
            }
        }
    }
    out.sort_by_key(|&(x, y)| (y, x));
    out
}

/// A brush shape: which pixels of a box it covers, and the one that sits on the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brush {
    pub width: i32,
    pub height: i32,
    pub mask: Vec<bool>,
    pub handle: Pt,
}

impl Brush {
    /// One pixel.
    pub fn dot() -> Brush {
        Brush::square(1)
    }

    pub fn square(side: i32) -> Brush {
        let side = side.max(1);
        Brush { width: side, height: side, mask: vec![true; (side * side) as usize], handle: ((side - 1) / 2, (side - 1) / 2) }
    }

    /// A round brush this many pixels across.
    pub fn round(diameter: i32) -> Brush {
        let d = diameter.max(1);
        let mut mask = Vec::new();
        for j in 0..d {
            for i in 0..d {
                let (u, v) = (2 * i - (d - 1), 2 * j - (d - 1));
                mask.push(u * u + v * v <= d * d - d);
            }
        }
        Brush { width: d, height: d, mask, handle: ((d - 1) / 2, (d - 1) / 2) }
    }

    /// The pixels of one copy with its handle at `at`.
    pub fn stamp(&self, at: Pt) -> Vec<Pt> {
        let mut out = Vec::new();
        for j in 0..self.height {
            for i in 0..self.width {
                if self.mask[(j * self.width + i) as usize] {
                    out.push((at.0 - self.handle.0 + i, at.1 - self.handle.1 + j));
                }
            }
        }
        out
    }
}

/// A brush stamped along a path: on its first pixel, then every `spacing` pixels along it (1 is solid). Each pixel
/// once, in order row by row.
pub fn stamp_path(brush: &Brush, path: &[Pt], spacing: usize) -> Vec<Pt> {
    let step = spacing.max(1);
    let centres: Vec<Pt> = path.iter().copied().step_by(step).collect();
    if let Some(points) = stamp_grid(brush, &centres) {
        return points;
    }
    unique(centres.iter().flat_map(|&p| brush.stamp(p)))
}

/// The union of the brush at each centre, row by row, worked out on a grid of the box they cover (so no sorting and
/// no pixel is looked at twice): the same pixels, in the same order, as sorting every stamp. None when the box is
/// too large for a grid to be the cheaper way.
fn stamp_grid(brush: &Brush, centres: &[Pt]) -> Option<Vec<Pt>> {
    let (&(fx, fy), rest) = centres.split_first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (fx, fy, fx, fy);
    for &(x, y) in rest {
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    let (ox, oy) = (x0 - brush.handle.0, y0 - brush.handle.1);
    let (w, h) = ((x1 - x0 + brush.width) as i64, (y1 - y0 + brush.height) as i64);
    if brush.width <= 0 || brush.height <= 0 || w * h > 4_000_000 {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    let mut grid = vec![false; w * h];
    let (bw, bh) = (brush.width as usize, brush.height as usize);
    for &(cx, cy) in centres {
        let (gx, gy) = ((cx - x0) as usize, (cy - y0) as usize);
        for j in 0..bh {
            let dst = &mut grid[(gy + j) * w + gx..][..bw];
            for (d, &m) in dst.iter_mut().zip(&brush.mask[j * bw..][..bw]) {
                *d |= m;
            }
        }
    }
    let mut out = Vec::new();
    for (j, row) in grid.chunks_exact(w).enumerate() {
        for (i, &on) in row.iter().enumerate() {
            if on {
                out.push((ox + i as i32, oy + j as i32));
            }
        }
    }
    Some(out)
}

/// A line drawn with a brush.
pub fn brush_line(brush: &Brush, a: Pt, b: Pt, spacing: usize) -> Vec<Pt> {
    stamp_path(brush, &line(a, b), spacing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(points: &[Pt]) -> BTreeSet<Pt> {
        points.iter().copied().collect()
    }

    #[test]
    fn lines_are_bresenham_exact() {
        for (a, b) in [((0, 0), (10, 3)), ((5, 5), (-4, 9)), ((0, 0), (0, 7)), ((3, 3), (3, 3)), ((0, 0), (4, 12)), ((9, 1), (0, 0))] {
            let pts = line(a, b);
            let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
            assert_eq!(pts.len() as i32, (b.0 - a.0).abs().max((b.1 - a.1).abs()) + 1);
            assert_eq!((pts[0], *pts.last().unwrap()), (a, b));
            if pts.len() == 1 {
                continue;
            }
            for &(x, y) in &pts {
                // Every pixel is within half a pixel of the true line along the minor axis.
                let off = if dx.abs() >= dy.abs() {
                    let ideal = a.1 as f64 + dy * (x - a.0) as f64 / dx;
                    (y as f64 - ideal).abs()
                } else {
                    let ideal = a.0 as f64 + dx * (y - a.1) as f64 / dy;
                    (x as f64 - ideal).abs()
                };
                assert!(off <= 0.5 + 1e-9, "{a:?}-{b:?} at {x},{y}: {off}");
            }
            for w in pts.windows(2) {
                assert!((w[1].0 - w[0].0).abs() <= 1 && (w[1].1 - w[0].1).abs() <= 1);
            }
        }
    }

    #[test]
    fn a_circle_of_radius_five_is_the_same_each_time_and_symmetric() {
        let c = circle((0, 0), 5);
        assert_eq!(c, circle((0, 0), 5));
        let o = set(&c.outline);
        for &(x, y) in &o {
            assert!(o.contains(&(-x, y)) && o.contains(&(x, -y)) && o.contains(&(y, x)), "{x},{y}");
        }
        // The axes' ends are on it, and nothing is further out than the radius allows.
        assert!(o.contains(&(5, 0)) && o.contains(&(0, 5)));
        assert!(o.iter().all(|&(x, y)| x.abs() <= 5 && y.abs() <= 5));
        let f = set(&c.fill);
        assert!(o.is_subset(&f));
        assert!(f.contains(&(0, 0)) && f.contains(&(3, 3)) && !f.contains(&(5, 5)));
        // Each row of the fill is one unbroken run.
        for y in -5..=5 {
            let xs: Vec<i32> = f.iter().filter(|p| p.1 == y).map(|p| p.0).collect();
            assert_eq!(xs.len() as i32, xs.iter().max().unwrap() - xs.iter().min().unwrap() + 1);
        }
    }

    #[test]
    fn an_ellipse_is_symmetric_and_turns_by_quarters_exactly() {
        let e = ellipse((10, 10), 8, 3, 0.0);
        let o = set(&e.outline);
        for &(x, y) in &o {
            assert!(o.contains(&(20 - x, y)) && o.contains(&(x, 20 - y)));
        }
        let turned = ellipse((10, 10), 8, 3, 90.0);
        assert_eq!(turned, ellipse((10, 10), 3, 8, 0.0));
        assert_eq!(ellipse((10, 10), 8, 3, 180.0), e);
    }

    #[test]
    fn a_turned_ellipse_leans_the_right_way_and_is_filled() {
        let e = ellipse((20, 20), 10, 3, 45.0);
        let f = set(&e.fill);
        assert!(f.contains(&(20, 20)));
        // Turned clockwise on the screen (y down), its long axis runs from top left to bottom right.
        assert!(f.contains(&(26, 26)) && f.contains(&(14, 14)));
        assert!(!f.contains(&(26, 14)) && !f.contains(&(14, 26)));
        assert!(set(&e.outline).is_subset(&f));
    }

    #[test]
    fn rectangles_are_edge_and_inside() {
        let r = rectangle((4, 7), (1, 2));
        assert_eq!(r.fill.len(), 4 * 6);
        assert_eq!(r.outline.len(), 4 * 6 - 2 * 4);
        assert!(!set(&r.outline).contains(&(2, 3)));
        assert!(set(&r.fill).contains(&(2, 3)));
    }

    /// Even-odd by crossing number, for checking the polygon's inside independently.
    fn inside(corners: &[Pt], x: i32, y: i32) -> bool {
        let mut c = false;
        let n = corners.len();
        for i in 0..n {
            let (p, q) = (corners[i], corners[(i + 1) % n]);
            if (p.1 > y) != (q.1 > y) {
                let at = f64::from(p.0) + f64::from(y - p.1) * f64::from(q.0 - p.0) / f64::from(q.1 - p.1);
                if f64::from(x) < at {
                    c = !c;
                }
            }
        }
        c
    }

    #[test]
    fn a_filled_polygon_covers_its_inside_and_nothing_more_concave_too() {
        let shapes: Vec<Vec<Pt>> = vec![
            vec![(2, 2), (12, 3), (8, 12)],
            // A U: the notch must stay empty.
            vec![(0, 0), (4, 0), (4, 6), (8, 6), (8, 0), (12, 0), (12, 10), (0, 10)],
            // A star-ish concave shape.
            vec![(10, 0), (13, 7), (20, 8), (14, 12), (16, 20), (10, 15), (4, 20), (6, 12), (0, 8), (7, 7)],
        ];
        for corners in shapes {
            let shape = polygon(&corners);
            let edge = set(&shape.outline);
            let fill = set(&shape.fill);
            assert!(edge.is_subset(&fill));
            for y in -1..=22 {
                for x in -1..=22 {
                    let expect = edge.contains(&(x, y)) || inside(&corners, x, y);
                    assert_eq!(fill.contains(&(x, y)), expect, "{corners:?} at {x},{y}");
                }
            }
        }
        let u = polygon(&[(0, 0), (4, 0), (4, 6), (8, 6), (8, 0), (12, 0), (12, 10), (0, 10)]);
        assert!(!set(&u.fill).contains(&(6, 2)));
        assert!(set(&u.fill).contains(&(2, 2)) && set(&u.fill).contains(&(6, 8)));
    }

    #[test]
    fn curves_run_from_one_end_to_the_other_through_the_bend() {
        let c = curve((0, 0), (10, 10), (20, 0));
        assert_eq!((c[0], *c.last().unwrap()), ((0, 0), (20, 0)));
        // A quadratic curve's middle is halfway between the bend and the chord's middle.
        assert!(c.contains(&(10, 5)));
        assert!(c.iter().all(|p| p.1 >= 0 && p.1 <= 5));
        for w in c.windows(2) {
            assert!((w[1].0 - w[0].0).abs() <= 1 && (w[1].1 - w[0].1).abs() <= 1);
        }
        assert_eq!(c, curve((0, 0), (10, 10), (20, 0)));
        let s = cubic_curve((0, 0), (0, 10), (10, 10), (10, 0));
        assert_eq!((s[0], *s.last().unwrap()), ((0, 0), (10, 0)));
    }

    #[test]
    fn flood_stops_at_edges_and_at_the_picture() {
        // A wall down column 3 of a 6x4 picture, with a gap at the bottom.
        let wall = |x: i32, y: i32| !(x == 3 && y < 3);
        let left = flood(6, 4, (0, 0), wall);
        assert!(left.contains(&(2, 0)) && left.contains(&(3, 3)) && left.contains(&(5, 0)));
        // The gap lets it round, so everything but the wall.
        assert_eq!(left.len(), 24 - 3);
        let closed = |x: i32, _y: i32| x != 3;
        let side = flood(6, 4, (0, 0), closed);
        assert_eq!(side.len(), 12);
        assert!(side.iter().all(|p| p.0 < 3));
        assert!(flood(6, 4, (3, 0), closed).is_empty());
        assert!(flood(6, 4, (9, 0), closed).is_empty());
    }

    #[test]
    fn round_brushes_are_symmetric_and_grow() {
        assert_eq!(Brush::round(1).stamp((5, 5)), vec![(5, 5)]);
        assert_eq!(Brush::round(2).stamp((0, 0)).len(), 4);
        let three = Brush::round(3);
        assert_eq!(three.stamp((5, 5)).len(), 5);
        let mut last = 0;
        for d in 1..12 {
            let b = Brush::round(d);
            let n = b.mask.iter().filter(|&&m| m).count();
            assert!(n >= last);
            last = n;
            for j in 0..d {
                for i in 0..d {
                    let at = |i: i32, j: i32| b.mask[(j * d + i) as usize];
                    assert_eq!(at(i, j), at(d - 1 - i, j));
                    assert_eq!(at(i, j), at(i, d - 1 - j));
                }
            }
        }
    }

    #[test]
    fn a_brush_stamped_with_spacing_leaves_gaps() {
        let b = Brush::square(1);
        let solid = brush_line(&b, (0, 0), (9, 0), 1);
        assert_eq!(solid.len(), 10);
        let dotted = brush_line(&b, (0, 0), (9, 0), 3);
        assert_eq!(dotted, vec![(0, 0), (3, 0), (6, 0), (9, 0)]);
        let thick = brush_line(&Brush::square(3), (5, 5), (5, 5), 1);
        assert_eq!(thick.len(), 9);
        assert!(thick.contains(&(4, 4)) && thick.contains(&(6, 6)));
    }

    #[test]
    fn styles_choose_the_layers() {
        let r = rectangle((0, 0), (3, 3));
        assert_eq!(r.layers(Style::Outline).len(), 1);
        assert_eq!(r.layers(Style::Both).len(), 2);
        assert_eq!(r.layers(Style::Filled)[0].len(), 16);
    }
}

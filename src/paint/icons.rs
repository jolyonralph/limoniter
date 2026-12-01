//! The Toolbox's icons, drawn here as small pixel pictures out of lines and shapes (nothing is copied from any other
//! program). Each is 16 by 12 pixels, put in one strip for the screen to draw scaled up with nearest-pixel sampling,
//! tinted to the colour the button wants. A button with two halves (outline above and left, filled below and right)
//! is the same shape drawn both ways and cut along the diagonal.

use super::raster::{self, Pt};
use eframe::egui::{Color32, ColorImage};

pub const W: usize = 16;
pub const H: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Dotted,
    Continuous,
    FreehandHalves,
    Line,
    Curve,
    Fill,
    Airbrush,
    RectangleHalves,
    CircleHalves,
    EllipseHalves,
    PolygonHalves,
    BrushSelector,
    Text,
    Grid,
    Symmetry,
    Magnify,
    Zoom,
    Undo,
    Clear,
    // The whole shapes a split button shows while one of its tools is chosen: just the outline, the filled shape,
    // and the filled shape with an outline round it.
    FreehandOutline,
    FreehandFilled,
    FreehandBoth,
    RectangleOutline,
    RectangleFilled,
    RectangleBoth,
    CircleOutline,
    CircleFilled,
    CircleBoth,
    EllipseOutline,
    EllipseFilled,
    EllipseBoth,
    PolygonOutline,
    PolygonFilled,
    PolygonBoth,
}

pub const ALL: [Icon; 34] = [
    Icon::Dotted,
    Icon::Continuous,
    Icon::FreehandHalves,
    Icon::Line,
    Icon::Curve,
    Icon::Fill,
    Icon::Airbrush,
    Icon::RectangleHalves,
    Icon::CircleHalves,
    Icon::EllipseHalves,
    Icon::PolygonHalves,
    Icon::BrushSelector,
    Icon::Text,
    Icon::Grid,
    Icon::Symmetry,
    Icon::Magnify,
    Icon::Zoom,
    Icon::Undo,
    Icon::Clear,
    Icon::FreehandOutline,
    Icon::FreehandFilled,
    Icon::FreehandBoth,
    Icon::RectangleOutline,
    Icon::RectangleFilled,
    Icon::RectangleBoth,
    Icon::CircleOutline,
    Icon::CircleFilled,
    Icon::CircleBoth,
    Icon::EllipseOutline,
    Icon::EllipseFilled,
    Icon::EllipseBoth,
    Icon::PolygonOutline,
    Icon::PolygonFilled,
    Icon::PolygonBoth,
];

type Bits = Vec<bool>;

fn blank() -> Bits {
    vec![false; W * H]
}

fn put(b: &mut Bits, pts: &[Pt]) {
    for &(x, y) in pts {
        if x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H {
            b[y as usize * W + x as usize] = true;
        }
    }
}

fn glyph(b: &mut Bits, rows: [&str; 5], x0: i32, y0: i32) {
    for (j, row) in rows.iter().enumerate() {
        for (i, c) in row.chars().enumerate() {
            if c == '#' {
                put(b, &[(x0 + i as i32, y0 + j as i32)]);
            }
        }
    }
}

/// The shapes the split buttons are drawn from.
fn freehand_shape() -> raster::Shape {
    raster::polygon(&[(2, 8), (3, 4), (6, 2), (9, 4), (12, 3), (14, 7), (11, 10), (6, 10)])
}

fn rectangle_shape() -> raster::Shape {
    raster::rectangle((2, 2), (13, 9))
}

fn circle_shape() -> raster::Shape {
    raster::circle((8, 6), 5)
}

fn ellipse_shape() -> raster::Shape {
    raster::ellipse((8, 6), 7, 4, 0.0)
}

fn polygon_shape() -> raster::Shape {
    raster::polygon(&[(2, 9), (4, 2), (11, 1), (14, 6), (9, 10)])
}

/// A whole shape in one style. With only one colour to draw in, "filled and outlined" is the filled shape set a pixel
/// in from a ring of gap, so that the outline reads as a separate line round it.
fn whole(shape: &raster::Shape, style: raster::Style) -> Bits {
    let mut b = blank();
    match style {
        raster::Style::Outline => put(&mut b, &shape.outline),
        raster::Style::Filled => put(&mut b, &shape.fill),
        raster::Style::Both => {
            put(&mut b, &shape.outline);
            let edge: std::collections::HashSet<Pt> = shape.outline.iter().copied().collect();
            let inner: Vec<Pt> = shape
                .fill
                .iter()
                .copied()
                .filter(|&(x, y)| !(-1..=1).any(|dy| (-1..=1).any(|dx| edge.contains(&(x + dx, y + dy)))))
                .collect();
            put(&mut b, &inner);
        }
    }
    b
}

/// Both drawings of a shape cut along the diagonal.
fn halves(outline: &[Pt], filled: &[Pt]) -> Bits {
    let (mut o, mut f) = (blank(), blank());
    put(&mut o, outline);
    put(&mut f, filled);
    let mut out = blank();
    for y in 0..H {
        for x in 0..W {
            let upper_left = (x as f32 + 0.5) / W as f32 + (y as f32 + 0.5) / (H as f32) < 1.0;
            out[y * W + x] = if upper_left { o[y * W + x] } else { f[y * W + x] };
        }
    }
    out
}

/// The style a whole-shape icon draws.
fn whole_style(icon: Icon) -> raster::Style {
    match icon {
        Icon::FreehandOutline | Icon::RectangleOutline | Icon::CircleOutline | Icon::EllipseOutline | Icon::PolygonOutline => raster::Style::Outline,
        Icon::FreehandFilled | Icon::RectangleFilled | Icon::CircleFilled | Icon::EllipseFilled | Icon::PolygonFilled => raster::Style::Filled,
        _ => raster::Style::Both,
    }
}

/// The icon of a split button's shape as one whole drawing in a style, for when the button is chosen. `None` for an
/// icon that isn't one of the five split shapes.
pub fn whole_of(halves: Icon, style: raster::Style) -> Option<Icon> {
    use raster::Style::{Both, Filled, Outline};
    Some(match (halves, style) {
        (Icon::FreehandHalves, Outline) => Icon::FreehandOutline,
        (Icon::FreehandHalves, Filled) => Icon::FreehandFilled,
        (Icon::FreehandHalves, Both) => Icon::FreehandBoth,
        (Icon::RectangleHalves, Outline) => Icon::RectangleOutline,
        (Icon::RectangleHalves, Filled) => Icon::RectangleFilled,
        (Icon::RectangleHalves, Both) => Icon::RectangleBoth,
        (Icon::CircleHalves, Outline) => Icon::CircleOutline,
        (Icon::CircleHalves, Filled) => Icon::CircleFilled,
        (Icon::CircleHalves, Both) => Icon::CircleBoth,
        (Icon::EllipseHalves, Outline) => Icon::EllipseOutline,
        (Icon::EllipseHalves, Filled) => Icon::EllipseFilled,
        (Icon::EllipseHalves, Both) => Icon::EllipseBoth,
        (Icon::PolygonHalves, Outline) => Icon::PolygonOutline,
        (Icon::PolygonHalves, Filled) => Icon::PolygonFilled,
        (Icon::PolygonHalves, Both) => Icon::PolygonBoth,
        _ => return None,
    })
}

pub fn bitmap(icon: Icon) -> Bits {
    let mut b = blank();
    match icon {
        Icon::Dotted => {
            for (x, y) in [(1, 8), (4, 6), (7, 5), (10, 3), (13, 2)] {
                put(&mut b, &[(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]);
            }
        }
        Icon::Continuous => put(&mut b, &raster::polyline(&[(1, 9), (3, 4), (6, 8), (9, 3), (12, 7), (14, 4)], false)),
        Icon::FreehandHalves => {
            let shape = freehand_shape();
            return halves(&shape.outline, &shape.fill);
        }
        Icon::Line => put(&mut b, &raster::line((1, 10), (14, 1))),
        Icon::Curve => put(&mut b, &raster::curve((1, 10), (7, -3), (14, 10))),
        Icon::Fill => {
            put(&mut b, &raster::polygon(&[(2, 5), (10, 5), (9, 11), (3, 11)]).fill);
            put(&mut b, &raster::curve((3, 5), (6, -2), (9, 5)));
            put(&mut b, &[(12, 5), (12, 6), (13, 7), (12, 8), (13, 9), (12, 10)]);
        }
        Icon::Airbrush => {
            put(&mut b, &raster::rectangle((1, 5), (5, 8)).fill);
            put(&mut b, &[(6, 6), (8, 3), (8, 6), (8, 9), (10, 1), (10, 4), (10, 8), (11, 10), (12, 2), (12, 6), (13, 4), (14, 8), (13, 0)]);
        }
        Icon::RectangleHalves => {
            let s = rectangle_shape();
            return halves(&s.outline, &s.fill);
        }
        Icon::CircleHalves => {
            let s = circle_shape();
            return halves(&s.outline, &s.fill);
        }
        Icon::EllipseHalves => {
            let s = ellipse_shape();
            return halves(&s.outline, &s.fill);
        }
        Icon::PolygonHalves => {
            let s = polygon_shape();
            return halves(&s.outline, &s.fill);
        }
        Icon::BrushSelector => {
            let s = raster::rectangle((2, 2), (13, 9));
            let dashed: Vec<Pt> = s.outline.into_iter().filter(|&(x, y)| (x + y) % 2 == 0).collect();
            put(&mut b, &dashed);
            put(&mut b, &[(7, 5), (8, 5), (7, 6), (8, 6)]);
        }
        Icon::Text => {
            put(&mut b, &raster::line((3, 10), (7, 1)));
            put(&mut b, &raster::line((7, 1), (11, 10)));
            put(&mut b, &raster::line((4, 7), (10, 7)));
        }
        Icon::Grid => {
            for x in [2, 6, 10, 14] {
                put(&mut b, &raster::line((x, 1), (x, 10)));
            }
            for y in [1, 4, 7, 10] {
                put(&mut b, &raster::line((2, y), (14, y)));
            }
        }
        Icon::Symmetry => {
            let dashes: Vec<Pt> = (0..12).filter(|y| y % 2 == 0).map(|y| (8, y)).collect();
            put(&mut b, &dashes);
            put(&mut b, &raster::polygon(&[(1, 2), (6, 6), (1, 10)]).fill);
            put(&mut b, &raster::polygon(&[(15, 2), (10, 6), (15, 10)]).outline);
        }
        Icon::Magnify => {
            put(&mut b, &raster::circle((6, 5), 4).outline);
            put(&mut b, &raster::line((9, 8), (14, 11)));
            put(&mut b, &raster::line((10, 8), (14, 10)));
        }
        Icon::Zoom => {
            put(&mut b, &raster::rectangle((1, 6), (5, 10)).fill);
            put(&mut b, &raster::rectangle((6, 1), (14, 9)).outline);
            put(&mut b, &raster::line((5, 7), (8, 4)));
            put(&mut b, &[(8, 5), (8, 4), (9, 4)]);
        }
        Icon::Undo => {
            put(&mut b, &raster::curve((12, 10), (14, 0), (4, 3)));
            put(&mut b, &raster::polygon(&[(1, 3), (5, 0), (5, 6)]).fill);
        }
        Icon::FreehandOutline | Icon::FreehandFilled | Icon::FreehandBoth => return whole(&freehand_shape(), whole_style(icon)),
        Icon::RectangleOutline | Icon::RectangleFilled | Icon::RectangleBoth => return whole(&rectangle_shape(), whole_style(icon)),
        Icon::CircleOutline | Icon::CircleFilled | Icon::CircleBoth => return whole(&circle_shape(), whole_style(icon)),
        Icon::EllipseOutline | Icon::EllipseFilled | Icon::EllipseBoth => return whole(&ellipse_shape(), whole_style(icon)),
        Icon::PolygonOutline | Icon::PolygonFilled | Icon::PolygonBoth => return whole(&polygon_shape(), whole_style(icon)),
        Icon::Clear => {
            glyph(&mut b, ["###", "#..", "#..", "#..", "###"], 1, 3);
            glyph(&mut b, ["#..", "#..", "#..", "#..", "###"], 5, 3);
            glyph(&mut b, ["##.", "#.#", "##.", "#.#", "#.#"], 9, 3);
        }
    }
    b
}

/// All the icons side by side, white where set and clear elsewhere.
pub fn strip() -> ColorImage {
    let mut pixels = vec![Color32::TRANSPARENT; W * ALL.len() * H];
    for (n, icon) in ALL.iter().enumerate() {
        let b = bitmap(*icon);
        for y in 0..H {
            for x in 0..W {
                if b[y * W + x] {
                    pixels[y * W * ALL.len() + n * W + x] = Color32::WHITE;
                }
            }
        }
    }
    ColorImage::new([W * ALL.len(), H], pixels)
}

/// Where an icon is in the strip, as a fraction of its width.
pub fn span(icon: Icon) -> (f32, f32) {
    let n = ALL.iter().position(|i| *i == icon).unwrap_or(0);
    (n as f32 / ALL.len() as f32, (n + 1) as f32 / ALL.len() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_something_drawn_and_the_halves_differ_across_the_diagonal() {
        for icon in ALL {
            assert!(bitmap(icon).iter().any(|&p| p), "{icon:?}");
        }
        let b = bitmap(Icon::RectangleHalves);
        // Inside the shape: filled below and right of the diagonal, hollow above and left of it.
        assert!(b[8 * W + 10], "filled half");
        assert!(!b[4 * W + 4], "hollow half");
    }

    #[test]
    fn the_whole_icons_are_the_shape_in_one_style() {
        use raster::Style::{Both, Filled, Outline};
        let count = |i: Icon| bitmap(i).iter().filter(|&&p| p).count();
        for halves in [Icon::FreehandHalves, Icon::RectangleHalves, Icon::CircleHalves, Icon::EllipseHalves, Icon::PolygonHalves] {
            let (o, f, both) = (whole_of(halves, Outline).unwrap(), whole_of(halves, Filled).unwrap(), whole_of(halves, Both).unwrap());
            assert!(count(o) > 0 && count(o) < count(f), "{halves:?}: the outline is lighter than the filled shape");
            assert_ne!(bitmap(f), bitmap(both), "{halves:?}: filled and outlined looks different from filled");
            assert_ne!(bitmap(o), bitmap(both));
            assert_ne!(bitmap(o), bitmap(halves));
        }
        // The rectangle's middle is hollow in the outline and set in the filled one, with a ring of gap in the third.
        assert!(!bitmap(Icon::RectangleOutline)[5 * W + 7] && bitmap(Icon::RectangleFilled)[5 * W + 7] && bitmap(Icon::RectangleBoth)[5 * W + 7]);
        assert!(bitmap(Icon::RectangleFilled)[3 * W + 4] && !bitmap(Icon::RectangleBoth)[3 * W + 4] && bitmap(Icon::RectangleBoth)[2 * W + 4]);
    }
}

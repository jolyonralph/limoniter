//! CSS shadows: `box-shadow` and `text-shadow` built from layers, and written as CSS, as a Tailwind class and as an SVG
//! `<filter>`. No window here: `web_tools_ui` draws it.

use crate::colour_picker::Rgb;

/// One layer of a shadow.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub rgb: Rgb,
    /// 0 to 255.
    pub alpha: u8,
    pub inset: bool,
}

impl Layer {
    pub fn new(x: f32, y: f32, blur: f32, spread: f32, rgb: Rgb, alpha: u8) -> Layer {
        Layer { x, y, blur, spread, rgb, alpha, inset: false }
    }
}

/// What the shadow is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Box,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Soft,
    Hard,
    Long,
    Neumorphic,
    Glow,
}

impl Preset {
    pub const ALL: [Preset; 5] = [Preset::Soft, Preset::Hard, Preset::Long, Preset::Neumorphic, Preset::Glow];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Soft => "Soft",
            Preset::Hard => "Hard",
            Preset::Long => "Long",
            Preset::Neumorphic => "Neumorphic",
            Preset::Glow => "Glow",
        }
    }

    pub fn layers(self) -> Vec<Layer> {
        match self {
            Preset::Soft => vec![Layer::new(0.0, 1.0, 2.0, 0.0, [0, 0, 0], 38), Layer::new(0.0, 4.0, 8.0, 0.0, [0, 0, 0], 38), Layer::new(0.0, 12.0, 24.0, 0.0, [0, 0, 0], 38)],
            Preset::Hard => vec![Layer::new(6.0, 6.0, 0.0, 0.0, [0, 0, 0], 255)],
            Preset::Long => (1..=12).map(|i| Layer::new(i as f32, i as f32, 0.0, 0.0, [30, 41, 59], 255 - (i as u8) * 12)).collect(),
            // Light from the top left on a grey that both shadows are worked from.
            Preset::Neumorphic => vec![Layer::new(8.0, 8.0, 16.0, 0.0, [163, 177, 198], 255), Layer::new(-8.0, -8.0, 16.0, 0.0, [255, 255, 255], 255)],
            Preset::Glow => vec![Layer::new(0.0, 0.0, 8.0, 0.0, [56, 189, 248], 255), Layer::new(0.0, 0.0, 24.0, 4.0, [56, 189, 248], 140)],
        }
    }
}

/// A number the way CSS is written: no trailing zeros, no unit on zero.
pub fn num(v: f32) -> String {
    let v = (v * 100.0).round() / 100.0;
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn length(v: f32) -> String {
    if v == 0.0 { "0".into() } else { format!("{}px", num(v)) }
}

/// A colour with its alpha: `#rrggbb`, or `rgb(r g b / a)` when it isn't solid.
pub fn colour(rgb: Rgb, alpha: u8) -> String {
    if alpha == 255 {
        crate::gradient_css::hex(rgb)
    } else {
        format!("rgb({} {} {} / {})", rgb[0], rgb[1], rgb[2], num(f32::from(alpha) / 255.0))
    }
}

/// One layer's value. Text shadows have no spread and can't be inset.
pub fn layer_value(l: &Layer, kind: Kind) -> String {
    let mut parts = Vec::new();
    if kind == Kind::Box && l.inset {
        parts.push("inset".to_string());
    }
    parts.push(length(l.x));
    parts.push(length(l.y));
    if l.blur != 0.0 || (kind == Kind::Box && l.spread != 0.0) {
        parts.push(length(l.blur.max(0.0)));
    }
    if kind == Kind::Box && l.spread != 0.0 {
        parts.push(length(l.spread));
    }
    parts.push(colour(l.rgb, l.alpha));
    parts.join(" ")
}

/// All the layers, comma separated; `none` for no layers.
pub fn value(layers: &[Layer], kind: Kind) -> String {
    if layers.is_empty() { "none".into() } else { layers.iter().map(|l| layer_value(l, kind)).collect::<Vec<_>>().join(", ") }
}

pub fn css(layers: &[Layer], kind: Kind) -> String {
    format!("{}: {};", if kind == Kind::Box { "box-shadow" } else { "text-shadow" }, value(layers, kind))
}

/// Tailwind's arbitrary value: spaces become underscores. A text shadow is an arbitrary property, as Tailwind 3 has no
/// text-shadow class.
pub fn tailwind(layers: &[Layer], kind: Kind) -> String {
    let v = value(layers, kind).replace(", ", ",").replace(' ', "_");
    match kind {
        Kind::Box => format!("shadow-[{v}]"),
        Kind::Text => format!("[text-shadow:{v}]"),
    }
}

/// An SVG `<filter>` with a drop shadow for each layer, under the graphic. A filter has no spread or inset, so those
/// layers are written without them: the notes say which.
pub fn svg_filter(layers: &[Layer], id: &str) -> String {
    let mut out = format!("<filter id=\"{id}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\">\n");
    for (i, l) in layers.iter().enumerate() {
        out.push_str(&format!(
            "  <feGaussianBlur in=\"SourceAlpha\" stdDeviation=\"{}\" result=\"b{i}\"/>\n  <feOffset in=\"b{i}\" dx=\"{}\" dy=\"{}\" result=\"o{i}\"/>\n  <feFlood flood-color=\"{}\" flood-opacity=\"{}\" result=\"c{i}\"/>\n  <feComposite in=\"c{i}\" in2=\"o{i}\" operator=\"in\" result=\"s{i}\"/>\n",
            num(l.blur.max(0.0) / 2.0),
            num(l.x),
            num(l.y),
            crate::gradient_css::hex(l.rgb),
            num(f32::from(l.alpha) / 255.0)
        ));
    }
    out.push_str("  <feMerge>\n");
    // The first layer is the top one in CSS, so it merges last of the shadows.
    for i in (0..layers.len()).rev() {
        out.push_str(&format!("    <feMergeNode in=\"s{i}\"/>\n"));
    }
    out.push_str("    <feMergeNode in=\"SourceGraphic\"/>\n  </feMerge>\n</filter>");
    out
}

/// What the written filter leaves out.
pub fn svg_notes(layers: &[Layer]) -> Option<&'static str> {
    layers.iter().any(|l| l.spread != 0.0 || l.inset).then_some("A filter can't spread or inset a shadow: those layers are written without them.")
}


// ---- How a browser draws the blur ----
//
// CSS says a shadow's blur is a Gaussian whose standard deviation is half the blur radius, applied after the spread
// has grown or shrunk the shape, following the box's rounded corners. An inset shadow is the same blur of what lies
// outside the shape, kept inside the box. This draws that on the CPU, for the preview.

/// The Gaussian's standard deviation, in pixels, for a blur radius.
pub fn sigma(blur: f32) -> f32 {
    blur.max(0.0) / 2.0
}

/// The Gaussian bell: 1 / (sigma * sqrt(2 pi)) * exp(-x^2 / (2 sigma^2)).
pub fn gaussian(x: f32, sigma: f32) -> f32 {
    (-(x * x) / (2.0 * sigma * sigma)).exp() / (sigma * std::f32::consts::TAU.sqrt())
}

/// The weights of a blur along a line, from the centre outwards (index 0 is the centre), cut at three standard
/// deviations and made to add up to one.
pub fn kernel(sigma: f32) -> Vec<f32> {
    let reach = (sigma * 3.0).ceil().max(1.0) as usize;
    let mut weights: Vec<f32> = (0..=reach).map(|i| gaussian(i as f32, sigma)).collect();
    let total: f32 = weights[0] + 2.0 * weights[1..].iter().sum::<f32>();
    weights.iter_mut().for_each(|w| *w /= total);
    weights
}

/// A grid of numbers from 0 to 1, row by row.
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
}

impl Mask {
    pub fn new(width: usize, height: usize) -> Mask {
        Mask { width, height, values: vec![0.0; width * height] }
    }

    /// Blurs the grid with a Gaussian of this standard deviation (in grid cells): along the rows, then the columns.
    /// What is beyond the edge counts as the edge's own value, so a shape that runs off the grid stays solid.
    pub fn blur(&mut self, sigma: f32) {
        if sigma < 0.05 || self.values.is_empty() {
            return;
        }
        let weights = kernel(sigma);
        let (w, h) = (self.width, self.height);
        let mut across = vec![0.0f32; self.values.len()];
        for y in 0..h {
            let row = &self.values[y * w..(y + 1) * w];
            for x in 0..w {
                let mut sum = weights[0] * row[x];
                for (i, weight) in weights.iter().enumerate().skip(1) {
                    sum += weight * (row[x.saturating_sub(i)] + row[(x + i).min(w - 1)]);
                }
                across[y * w + x] = sum;
            }
        }
        for x in 0..w {
            for y in 0..h {
                let mut sum = weights[0] * across[y * w + x];
                for (i, weight) in weights.iter().enumerate().skip(1) {
                    sum += weight * (across[y.saturating_sub(i) * w + x] + across[(y + i).min(h - 1) * w + x]);
                }
                self.values[y * w + x] = sum;
            }
        }
    }

    /// The value at a point given in cells (the middle of cell 0, 0 is 0.0, 0.0), between cells' values.
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0.0, (self.width - 1) as f32), y.clamp(0.0, (self.height - 1) as f32));
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let v = |x: usize, y: usize| self.values[y * self.width + x];
        (v(x0, y0) * (1.0 - fx) + v(x1, y0) * fx) * (1.0 - fy) + (v(x0, y1) * (1.0 - fx) + v(x1, y1) * fx) * fy
    }
}

/// A rounded rectangle, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Shape {
    /// Moved by an offset and grown by the spread (which also grows the corners' radius, as CSS has it, but never
    /// below square; a spread that eats the whole shape leaves nothing).
    pub fn offset_and_spread(self, dx: f32, dy: f32, spread: f32) -> Shape {
        Shape { x: self.x + dx - spread, y: self.y + dy - spread, width: (self.width + 2.0 * spread).max(0.0), height: (self.height + 2.0 * spread).max(0.0), radius: (self.radius + spread).max(0.0) }
    }

    /// How far a point is outside the shape (negative inside), in pixels.
    pub fn distance(&self, px: f32, py: f32) -> f32 {
        let (half_w, half_h) = (self.width / 2.0, self.height / 2.0);
        let r = self.radius.min(half_w).min(half_h);
        let (qx, qy) = ((px - (self.x + half_w)).abs() - (half_w - r), (py - (self.y + half_h)).abs() - (half_h - r));
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
    }

    /// How much of a one-pixel square centred on a point the shape covers, roughly: 0 to 1.
    pub fn cover(&self, px: f32, py: f32, pixel: f32) -> f32 {
        if self.width <= 0.0 || self.height <= 0.0 {
            return 0.0;
        }
        (0.5 - self.distance(px, py) / pixel).clamp(0.0, 1.0)
    }
}

/// The picture of a box with its shadows: `width` by `height` pixels as RGBA, the box's `body` over `background`.
/// A large blur is worked out on a coarser grid (it is smooth, so nothing is lost) to keep dragging quick.
pub fn render_box(width: usize, height: usize, body: Shape, layers: &[Layer], background: Rgb, element: Rgb) -> Vec<u8> {
    let mut canvas: Vec<[f32; 3]> = vec![[f32::from(background[0]), f32::from(background[1]), f32::from(background[2])]; width * height];
    let paint = |canvas: &mut Vec<[f32; 3]>, l: &Layer, mask_at: &dyn Fn(usize, usize) -> f32| {
        let colour = [f32::from(l.rgb[0]), f32::from(l.rgb[1]), f32::from(l.rgb[2])];
        let strength = f32::from(l.alpha) / 255.0;
        for y in 0..height {
            for x in 0..width {
                let a = strength * mask_at(x, y).clamp(0.0, 1.0);
                if a > 0.0 {
                    let c = &mut canvas[y * width + x];
                    for k in 0..3 {
                        c[k] += (colour[k] - c[k]) * a;
                    }
                }
            }
        }
    };
    // Outer shadows, the last layer first: the first is the one on top. They are not drawn under the box.
    for l in layers.iter().rev().filter(|l| !l.inset) {
        let shape = body.offset_and_spread(l.x, l.y, l.spread);
        let blurred = blurred_mask(width, height, sigma(l.blur), |px, py, pixel| shape.cover(px, py, pixel));
        paint(&mut canvas, l, &|x, y| blurred(x, y) * (1.0 - body.cover(x as f32 + 0.5, y as f32 + 0.5, 1.0)));
    }
    for (i, c) in canvas.iter_mut().enumerate() {
        let a = body.cover((i % width) as f32 + 0.5, (i / width) as f32 + 0.5, 1.0);
        for k in 0..3 {
            c[k] += (f32::from(element[k]) - c[k]) * a;
        }
    }
    // Inset shadows: the blur of everything outside the shape moved in by the spread, kept inside the box.
    for l in layers.iter().rev().filter(|l| l.inset) {
        let hole = body.offset_and_spread(l.x, l.y, -l.spread);
        let blurred = blurred_mask(width, height, sigma(l.blur), |px, py, pixel| 1.0 - hole.cover(px, py, pixel));
        paint(&mut canvas, l, &|x, y| blurred(x, y) * body.cover(x as f32 + 0.5, y as f32 + 0.5, 1.0));
    }
    canvas.iter().flat_map(|c| [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]).collect()
}

/// A shape's coverage, blurred, as a function of the pixel. The grid it is worked on reaches three standard
/// deviations past the picture on every side, so shapes just outside still bleed in.
fn blurred_mask(width: usize, height: usize, sigma: f32, cover: impl Fn(f32, f32, f32) -> f32) -> impl Fn(usize, usize) -> f32 {
    // Cells of `step` pixels: the blur is about six cells wide at most.
    let step = (sigma / 6.0).ceil().max(1.0);
    let pad = (sigma * 3.0).ceil();
    let (cols, rows) = (((width as f32 + 2.0 * pad) / step).ceil() as usize + 1, ((height as f32 + 2.0 * pad) / step).ceil() as usize + 1);
    let mut mask = Mask::new(cols, rows);
    for row in 0..rows {
        for col in 0..cols {
            mask.values[row * cols + col] = cover(col as f32 * step - pad + step / 2.0, row as f32 * step - pad + step / 2.0, step);
        }
    }
    mask.blur(sigma / step);
    move |x, y| mask.at((x as f32 + 0.5 + pad - step / 2.0) / step, (y as f32 + 0.5 + pad - step / 2.0) / step)
}

/// The offset a layer is dragged to: where it started, plus how far the pointer has moved, whole pixels; with Shift
/// held only the longer way counts.
pub fn dragged_offset(start: (f32, f32), moved: (f32, f32), one_axis: bool) -> (f32, f32) {
    let (mut dx, mut dy) = (moved.0.round(), moved.1.round());
    if one_axis {
        if dx.abs() >= dy.abs() { dy = 0.0 } else { dx = 0.0 }
    }
    (start.0 + dx, start.1 + dy)
}

/// A text shadow as the copies of the text that make it: offsets from the shadow's place and the share of its colour
/// each carries. The Gaussian's weights are taken on a square grid of points a standard deviation apart in
/// steps of a half, three deviations out, and the shares add up to one.
pub fn text_blur_copies(blur: f32) -> Vec<(f32, f32, f32)> {
    let s = sigma(blur);
    if s < 0.5 {
        return vec![(0.0, 0.0, 1.0)];
    }
    let step = s / 2.0;
    let reach = 6i32;
    let mut copies: Vec<(f32, f32, f32)> = Vec::new();
    for j in -reach..=reach {
        for i in -reach..=reach {
            let (dx, dy) = (i as f32 * step, j as f32 * step);
            let w = gaussian(dx, s) * gaussian(dy, s);
            // Beyond three deviations the shadow is too faint to matter.
            if dx * dx + dy * dy <= 9.0 * s * s {
                copies.push((dx, dy, w));
            }
        }
    }
    let total: f32 = copies.iter().map(|c| c.2).sum();
    copies.iter_mut().for_each(|c| c.2 /= total);
    copies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_is_written_as_css_has_it() {
        let l = Layer { x: 2.0, y: 4.0, blur: 8.0, spread: -1.0, rgb: [0, 0, 0], alpha: 51, inset: true };
        assert_eq!(layer_value(&l, Kind::Box), "inset 2px 4px 8px -1px rgb(0 0 0 / 0.2)");
        // A text shadow leaves out what it can't have.
        assert_eq!(layer_value(&l, Kind::Text), "2px 4px 8px rgb(0 0 0 / 0.2)");
        assert_eq!(layer_value(&Layer::new(0.0, 0.0, 0.0, 0.0, [255, 0, 0], 255), Kind::Box), "0 0 #ff0000");
    }

    #[test]
    fn tailwind_swaps_spaces_for_underscores() {
        let p = Preset::Neumorphic.layers();
        assert_eq!(tailwind(&p, Kind::Box), "shadow-[8px_8px_16px_#a3b1c6,-8px_-8px_16px_#ffffff]");
        assert!(tailwind(&p, Kind::Text).starts_with("[text-shadow:8px_8px_16px"));
    }

    #[test]
    fn the_filter_has_a_shadow_a_layer_and_the_graphic_on_top() {
        let f = svg_filter(&Preset::Soft.layers(), "s");
        assert_eq!(f.matches("<feOffset").count(), 3);
        assert!(f.ends_with("<feMergeNode in=\"SourceGraphic\"/>\n  </feMerge>\n</filter>"));
        assert!(f.find("in=\"s2\"").unwrap() < f.find("in=\"s0\"").unwrap());
        assert!(svg_notes(&Preset::Soft.layers()).is_none());
        assert!(svg_notes(&Preset::Glow.layers()).is_some());
    }

    #[test]
    fn no_layers_is_none() {
        assert_eq!(css(&[], Kind::Box), "box-shadow: none;");
    }

    #[test]
    fn the_blur_follows_a_gaussian_with_sigma_half_the_blur() {
        assert_eq!(sigma(10.0), 5.0);
        // One lit cell in the middle: afterwards each cell holds the Gaussian's weight for its distance, in each
        // direction, as the discrete kernel has it.
        let mut m = Mask::new(41, 41);
        m.values[20 * 41 + 20] = 1.0;
        m.blur(3.0);
        let k = kernel(3.0);
        let at = |dx: usize, dy: usize| m.values[(20 + dy) * 41 + 20 + dx];
        for (dx, dy) in [(0, 0), (1, 0), (2, 3), (4, 4), (0, 7)] {
            assert!((at(dx, dy) - k[dx] * k[dy]).abs() < 1e-6, "{dx},{dy}");
        }
        // And the discrete kernel is the bell: its ratio between steps is exp(-(b^2 - a^2) / (2 sigma^2)).
        let ratio = k[3] / k[1];
        assert!((ratio - (-(9.0f32 - 1.0) / 18.0).exp()).abs() < 1e-5);
        let total: f32 = m.values.iter().sum();
        assert!((total - 1.0).abs() < 1e-4, "nothing is lost: {total}");
    }

    #[test]
    fn a_straight_edge_blurs_to_the_normal_curve() {
        // Cells 0 to 59 lit, so the edge is 59.5 cells along. Its blur is the normal distribution's cumulative value
        // at (59.5 - x) / sigma: 0.5398 at cell 59, 0.8643 at 54 (z 1.1), 0.9821 at 49 (z 2.1), 0.1357 at 65.
        let mut m = Mask::new(120, 3);
        for y in 0..3 {
            for x in 0..60 {
                m.values[y * 120 + x] = 1.0;
            }
        }
        m.blur(5.0);
        let at = |x: usize| m.values[120 + x];
        for (x, expected) in [(59, 0.5398), (54, 0.8643), (49, 0.9821), (65, 0.1357)] {
            assert!((at(x) - expected).abs() < 0.01, "cell {x}: {} against {expected}", at(x));
        }
    }

    fn lit(rgba: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * width + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    }

    #[test]
    fn a_box_shadow_is_blurred_after_the_spread_and_stays_off_the_box() {
        let body = Shape { x: 100.0, y: 60.0, width: 100.0, height: 60.0, radius: 0.0 };
        // Black, solid, 20 px of blur (sigma 10) and 10 px of spread, straight below.
        let layer = Layer { x: 0.0, y: 0.0, blur: 20.0, spread: 10.0, rgb: [0, 0, 0], alpha: 255, inset: false };
        let image = render_box(300, 180, body, std::slice::from_ref(&layer), [255, 255, 255], [255, 255, 255]);
        // The spread edge is 10 px out from the box; there the shadow is half strong (a straight edge).
        let on_edge = lit(&image, 300, 150, 60 + 60 + 10)[0] as f32 / 255.0;
        assert!((on_edge - 0.5).abs() < 0.04, "{on_edge}");
        // One sigma (10 px) inside the spread edge it is 84 per cent shadow, so 16 per cent light.
        let inside = lit(&image, 300, 150, 60 + 60 + 10 - 10)[0] as f32 / 255.0;
        assert!((inside - 0.1587).abs() < 0.03, "{inside}");
        // And one sigma outside: 16 per cent shadow, so 84 per cent light.
        let outside = lit(&image, 300, 150, 60 + 60 + 10 + 10)[0] as f32 / 255.0;
        assert!((outside - 0.8413).abs() < 0.03, "{outside}");
        // Far away there is none.
        assert_eq!(lit(&image, 300, 5, 5), [255, 255, 255]);
        // The box is painted over it in its own colour: the same white here, so give it another.
        let image = render_box(300, 180, body, &[Layer { rgb: [0, 0, 0], ..layer.clone() }], [255, 255, 255], [10, 200, 10]);
        assert_eq!(lit(&image, 300, 150, 90), [10, 200, 10]);
    }

    #[test]
    fn the_shadow_follows_the_rounded_corners() {
        let body = Shape { x: 100.0, y: 60.0, width: 100.0, height: 60.0, radius: 24.0 };
        let layer = Layer { x: 0.0, y: 0.0, blur: 0.0, spread: 0.0, rgb: [0, 0, 0], alpha: 255, inset: false };
        // With no blur the shadow is the box itself, and a spread of 10 gives it radius 34: the corner of its
        // bounding square, just inside the box's corner, stays light, and the middle of an edge is dark.
        let grown = Layer { spread: 10.0, ..layer.clone() };
        let image = render_box(300, 180, body, &[grown], [255, 255, 255], [255, 255, 255]);
        assert_eq!(lit(&image, 300, 91, 51), [255, 255, 255], "the square corner is bare");
        assert!(lit(&image, 300, 150, 52)[0] < 5, "the middle of the edge is shadow");
        // The corner of a plain rounded box is cut too.
        assert_eq!(lit(&image, 300, 100, 60).len(), 3);
    }

    #[test]
    fn an_inset_shadow_stays_inside_the_box() {
        let body = Shape { x: 100.0, y: 60.0, width: 100.0, height: 60.0, radius: 0.0 };
        // Pushed 10 px down: the top edge is shaded, the bottom edge isn't, and nothing leaks outside.
        let layer = Layer { x: 0.0, y: 10.0, blur: 0.0, spread: 0.0, rgb: [0, 0, 0], alpha: 255, inset: true };
        let image = render_box(300, 180, body, std::slice::from_ref(&layer), [255, 255, 255], [255, 255, 255]);
        assert_eq!(lit(&image, 300, 150, 65)[0], 0, "the top is shaded");
        assert_eq!(lit(&image, 300, 150, 100)[0], 255, "the middle is clear");
        assert_eq!(lit(&image, 300, 150, 55)[0], 255, "outside the box is untouched");
        // A blurred one fades in smoothly.
        let soft = Layer { blur: 20.0, ..layer.clone() };
        let image = render_box(300, 180, body, &[soft], [255, 255, 255], [255, 255, 255]);
        let (a, b, c) = (lit(&image, 300, 150, 61)[0], lit(&image, 300, 150, 70)[0], lit(&image, 300, 150, 90)[0]);
        assert!(a < b && b < c, "{a} {b} {c}");
    }

    #[test]
    fn text_blur_copies_are_the_gaussian_weights() {
        assert_eq!(text_blur_copies(0.0), vec![(0.0, 0.0, 1.0)]);
        let copies = text_blur_copies(12.0);
        let total: f32 = copies.iter().map(|c| c.2).sum();
        assert!((total - 1.0).abs() < 1e-5);
        // The middle copy against one a standard deviation (6 px) to the side: exp(-1/2) as strong.
        let centre = copies.iter().find(|c| c.0 == 0.0 && c.1 == 0.0).unwrap().2;
        let side = copies.iter().find(|c| (c.0 - 6.0).abs() < 1e-3 && c.1 == 0.0).unwrap().2;
        assert!((side / centre - (-0.5f32).exp()).abs() < 1e-4);
        // Symmetric.
        let left = copies.iter().find(|c| (c.0 + 6.0).abs() < 1e-3 && c.1 == 0.0).unwrap().2;
        assert!((left - side).abs() < 1e-9);
    }

    #[test]
    fn dragging_moves_whole_pixels_and_shift_keeps_one_axis() {
        assert_eq!(dragged_offset((2.0, 4.0), (10.4, -3.6), false), (12.0, 0.0));
        assert_eq!(dragged_offset((2.0, 4.0), (10.4, -3.6), true), (12.0, 4.0));
        assert_eq!(dragged_offset((2.0, 4.0), (1.0, -9.0), true), (2.0, -5.0));
    }
}

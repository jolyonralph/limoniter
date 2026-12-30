//! What is seen: the layers put together. In a palette mode the top visible pixel wins when its layer is at 100%
//! and Normal; anything else (another opacity, another blend mode, a part-clear pixel) is worked out in colour and
//! put back into the palette by nearest colour, so what is shown is what the machine would show. Pictures of
//! colours (true colour, HAM) keep the colours.

use super::page::{Blend, Layer, Page, PlaneView, Rect, Surface};
use super::palette::{Matcher, Palette, Rgb};

impl Blend {
    /// The colour a source makes on a backdrop in this mode (before opacity is applied).
    pub fn mix(self, backdrop: Rgb, src: Rgb) -> Rgb {
        let f = |b: u8, s: u8| -> u8 {
            let (b, s) = (f32::from(b) / 255.0, f32::from(s) / 255.0);
            let v = match self {
                Blend::Normal => s,
                Blend::Multiply => b * s,
                Blend::Screen => 1.0 - (1.0 - b) * (1.0 - s),
                Blend::Overlay => {
                    if b <= 0.5 {
                        2.0 * b * s
                    } else {
                        1.0 - 2.0 * (1.0 - b) * (1.0 - s)
                    }
                }
                Blend::Darken => b.min(s),
                Blend::Lighten => b.max(s),
                Blend::Add => (b + s).min(1.0),
                Blend::Difference => (b - s).abs(),
            };
            (v * 255.0).round() as u8
        };
        [f(backdrop[0], src[0]), f(backdrop[1], src[1]), f(backdrop[2], src[2])]
    }
}

/// A layer as it takes part: its opacity and mode may be other than its own (a merge treats the lowest as solid).
#[derive(Clone, Copy)]
pub struct Slot<'a> {
    pub layer: &'a Layer,
    pub opacity: u8,
    pub blend: Blend,
}

/// One pixel of the result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Px {
    pub rgb: Rgb,
    /// How much is there, 0 to 1.
    pub alpha: f32,
    /// The palette index, when it is exactly one layer's pixel.
    pub index: Option<u8>,
}

/// The layers that are shown, lowest first, as they are set.
pub fn slots(page: &Page) -> Vec<Slot<'_>> {
    page.layers.iter().filter(|l| l.props.visible).map(|l| Slot { layer: l, opacity: l.props.opacity, blend: l.props.blend }).collect()
}

fn layer_colour(layer: &Layer, palette: &Palette, view: PlaneView, x: i32, y: i32) -> Option<(Rgb, Option<u8>)> {
    let lx = x - layer.props.offset.0;
    let ly = y - layer.props.offset.1;
    if lx < 0 || ly < 0 || lx >= layer.width as i32 || ly >= layer.height as i32 {
        return None;
    }
    let i = ly as usize * layer.width + lx as usize;
    match &layer.surface {
        Surface::Indexed(v) => {
            // A plane that is switched off is seen as if its bit were 0; the pixel itself isn't touched.
            let seen = v[i] & !view.hidden;
            Some((palette.get(seen), Some(seen)))
        }
        Surface::Rgb(v) => Some((v[i], None)),
    }
}

/// The pixel the slots (lowest first) make at a place of the page, or none if there's nothing there.
pub fn composite(slots: &[Slot], palette: &Palette, x: i32, y: i32) -> Option<Px> {
    composite_view(slots, palette, PlaneView::default(), x, y)
}

/// `composite`, with some bitplanes switched off for looking.
pub fn composite_view(slots: &[Slot], palette: &Palette, view: PlaneView, x: i32, y: i32) -> Option<Px> {
    // Nothing under a solid, Normal pixel matters, so start from the highest of those.
    let solid = slots.iter().rposition(|s| s.opacity >= 100 && s.blend == Blend::Normal && s.layer.seen_alpha_at(x, y) == 255);
    let (mut rgb, mut alpha, mut index, from) = match solid {
        Some(k) => {
            let (c, i) = layer_colour(slots[k].layer, palette, view, x, y)?;
            (c, 1.0f32, i, k + 1)
        }
        None => ([0, 0, 0], 0.0, None, 0),
    };
    for s in &slots[from..] {
        let a = f32::from(s.layer.seen_alpha_at(x, y)) / 255.0 * f32::from(s.opacity.min(100)) / 100.0;
        if a <= 0.0 {
            continue;
        }
        let Some((src, src_index)) = layer_colour(s.layer, palette, view, x, y) else { continue };
        if alpha <= 0.0 {
            rgb = src;
            alpha = a;
            index = if a >= 1.0 { src_index } else { None };
            continue;
        }
        let blended = s.blend.mix(rgb, src);
        let out = a + alpha * (1.0 - a);
        let mixed = |k: usize| {
            let (cb, cs, bl) = (f32::from(rgb[k]), f32::from(src[k]), f32::from(blended[k]));
            ((alpha * (1.0 - a) * cb + a * ((1.0 - alpha) * cs + alpha * bl)) / out).round().clamp(0.0, 255.0) as u8
        };
        rgb = [mixed(0), mixed(1), mixed(2)];
        alpha = out;
        index = None;
    }
    (alpha > 0.0).then_some(Px { rgb, alpha, index })
}

/// The picture as seen, pixel by pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct Flat {
    pub width: usize,
    pub height: usize,
    /// The colours shown (in a palette mode, the palette's own).
    pub rgb: Vec<Rgb>,
    /// How solid each pixel is, 0 to 255. In a palette mode, 0 or 255.
    pub alpha: Vec<u8>,
    /// The palette index of each pixel; empty for a picture of colours.
    pub index: Vec<u8>,
}

impl Flat {
    pub fn new(page: &Page) -> Flat {
        let n = page.width * page.height;
        Flat { width: page.width, height: page.height, rgb: vec![[0, 0, 0]; n], alpha: vec![0; n], index: if page.is_indexed() { vec![0; n] } else { Vec::new() } }
    }

    /// Red, green, blue and alpha, row by row, for a texture or a PNG. Nothing, and the palette's transparent colour,
    /// are clear.
    pub fn rgba(&self, transparent: Option<u8>) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rgb.len() * 4);
        for (i, c) in self.rgb.iter().enumerate() {
            let clear = !self.index.is_empty() && Some(self.index[i]) == transparent;
            out.extend_from_slice(&[c[0], c[1], c[2], if clear { 0 } else { self.alpha[i] }]);
        }
        out
    }
}

/// The picture as it is, whatever bitplanes are switched off for looking: for saving, picking up and filling. A HAM
/// picture is its HAM result here, as the Amiga shows it.
pub fn flatten(page: &Page) -> Flat {
    let mut flat = composite_all(page);
    ham_show(page, &mut flat, page.rect());
    levels_show(page, &mut flat, page.rect());
    flat
}

/// The layers put together as they are painted, with no HAM result: a HAM picture's true colours, which are what its
/// values are made from.
pub fn composite_all(page: &Page) -> Flat {
    let mut flat = Flat::new(page);
    flatten_with(page, &mut flat, page.rect(), PlaneView::default());
    flat
}

/// One rectangle of the layers put together as they are painted (no HAM result), into `flat`.
pub fn composite_rect(page: &Page, flat: &mut Flat, rect: Rect) {
    flatten_with(page, flat, rect, PlaneView::default());
}

/// For a HAM picture, replaces the colours of the rows `rect` touches with what the HAM values make of them: the
/// kept values, or in the values view the values the layers hold. A HAM picture has no see-through pixels.
fn ham_show(page: &Page, flat: &mut Flat, rect: Rect) {
    let (Some(ham), r) = (&page.ham, rect.intersect(page.rect())) else { return };
    if r.is_empty() {
        return;
    }
    let w = page.width;
    let (a, b) = (r.y0 as usize * w, r.y1 as usize * w);
    let mut seen = if ham.values_mode { super::ham_encode::decode(&super::page::wide(&flat.index[a..b]), w, &page.palette.colours, ham.bits) } else { super::ham_encode::decode(&ham.values[a..b], w, &page.palette.colours, ham.bits) };
    // What an open stroke has painted lies over the picture in its own colours, until the stroke ends and the values
    // are worked out.
    if !ham.values_mode
        && let Some(painted) = page.ham_painted()
        && painted.len() >= b
    {
        for (k, s) in seen.iter_mut().enumerate() {
            if painted[a + k] {
                *s = flat.rgb[a + k];
            }
        }
    }
    flat.rgb[a..b].copy_from_slice(&seen);
    // A HAM picture can have see-through places too (a New picture that starts clear): the layers' coverage stands.
}

/// For a picture of colours with five bits of each (AAA's 16-bit pixels), the nearest the machine has: the layers keep
/// the colours as they were painted.
fn levels_show(page: &Page, flat: &mut Flat, rect: Rect) {
    let r = rect.intersect(page.rect());
    if page.format.kind != super::format::Kind::TrueColour || page.format.depth != 5 || r.is_empty() {
        return;
    }
    for y in r.y0 as usize..r.y1 as usize {
        for c in &mut flat.rgb[y * page.width + r.x0 as usize..y * page.width + r.x1 as usize] {
            *c = c.map(|v| {
                let five = ((u16::from(v) * 31 + 127) / 255) as u8;
                five << 3 | five >> 2
            });
        }
    }
}

/// For a CGA composite picture, the colours of the groups of four pixels as the monitor shows them.
fn composite_show(page: &Page, flat: &mut Flat, rect: Rect) {
    let r = rect.intersect(page.rect());
    if super::composite::is_composite(page) && !r.is_empty() && page.plane_view == PlaneView::default() {
        super::composite::show_rows(page.width, &flat.index, &mut flat.rgb, r.y0 as usize, r.y1 as usize);
    }
}

/// The picture as it is shown on the screen, with the bitplane view applied.
pub fn flatten_shown(page: &Page) -> Flat {
    let mut flat = Flat::new(page);
    flatten_rect(page, &mut flat, page.rect());
    flat
}

/// Works out one rectangle of the picture again, as shown (with the bitplane view), into `flat` (made by
/// `Flat::new` for this page).
pub fn flatten_rect(page: &Page, flat: &mut Flat, rect: Rect) {
    let rect = display_rect(page, rect);
    flatten_with(page, flat, rect, if page.is_indexed() { page.plane_view } else { PlaneView::default() });
    ham_show(page, flat, rect);
    levels_show(page, flat, rect);
    composite_show(page, flat, rect);
    if let (true, Some(rule), true) = (page.attrs_only, page.format.cells, page.is_indexed()) {
        // Each cell as its PAPER with its INK inset: worked out for the whole cells in the rectangle. Only what's shown
        // changes; the pixels' colours (`index`) stay the picture's own, so that painting a cell's colours here works
        // on its real pixels and never takes the view's pattern into the picture.
        let r = rect.intersect(page.rect());
        let (w, h) = (page.width, page.height);
        let plain = flat.index.clone();
        let shown = super::cellpaint::attributes_view(&rule, page.background, (w, h), &plain, &page.attrs_now(&plain));
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let at = y as usize * w + x as usize;
                if flat.alpha[at] != 0 {
                    flat.rgb[at] = page.palette.get(shown[at]);
                }
            }
        }
    } else if let (true, Some(_), true) = (page.colours_hidden, page.format.cells, page.is_indexed()) {
        // The cells' colours hidden: the raw bitmap, set bits black and clear bits white.
        let r = rect.intersect(page.rect());
        let greys = page.bitmap_greys(&flat.index);
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let at = y as usize * page.width + x as usize;
                if flat.alpha[at] != 0 {
                    flat.rgb[at] = [greys[at]; 3];
                }
            }
        }
    }
}

/// The part of the picture to work out again when this rectangle changed: in the attributes-only and bitmap views a
/// change touches the whole cells it is in.
pub fn display_rect(page: &Page, rect: Rect) -> Rect {
    if super::composite::is_composite(page) {
        // Four pixels make a colour: whole groups of them.
        let r = rect.intersect(page.rect());
        return if r.is_empty() { r } else { Rect::new(r.x0 / 4 * 4, r.y0, ((r.x1 + 3) / 4 * 4).min(page.width as i32), r.y1) };
    }
    match page.format.cells {
        Some(rule) if page.attrs_only || page.colours_hidden => {
            let r = rect.intersect(page.rect());
            if r.is_empty() {
                return r;
            }
            let (cw, ch) = (rule.width as i32, rule.height as i32);
            Rect::new(r.x0 / cw * cw, r.y0 / ch * ch, ((r.x1 + cw - 1) / cw * cw).min(page.width as i32), ((r.y1 + ch - 1) / ch * ch).min(page.height as i32))
        }
        _ => rect,
    }
}

/// What `composite_view` gives for the common pixels, without its general working: nothing on any layer, or the
/// highest layer with anything on it is solid, at full opacity and Normal. None for the rest (part-clear pixels and
/// other opacities and modes), which the general working does.
fn quick(slots: &[Slot], palette: &Palette, view: PlaneView, x: i32, y: i32) -> Option<Option<Px>> {
    for s in slots.iter().rev() {
        let l = s.layer;
        let (lx, ly) = (x - l.props.offset.0, y - l.props.offset.1);
        if lx < 0 || ly < 0 || lx >= l.width as i32 || ly >= l.height as i32 {
            continue;
        }
        // What the layer's mask lets through, if it has one.
        let m = l.seen_alpha(ly as usize * l.width + lx as usize);
        if m == 0 {
            continue;
        }
        if m == 255 && s.opacity >= 100 && s.blend == Blend::Normal {
            let (rgb, index) = layer_colour(l, palette, view, x, y)?;
            return Some(Some(Px { rgb, alpha: 1.0, index }));
        }
        return None;
    }
    Some(None)
}

fn flatten_with(page: &Page, flat: &mut Flat, rect: Rect, view: PlaneView) {
    flatten_layers(page, flat, rect, view);
    // A tile map painted with pens shows each pen in its own character's colour.
    page.show_pen_colours(flat, rect);
}

fn flatten_layers(page: &Page, flat: &mut Flat, rect: Rect, view: PlaneView) {
    let r = rect.intersect(page.rect());
    let slots = slots(page);
    let indexed = page.is_indexed();
    let mut matcher: Option<Matcher> = None;
    let nothing = page.palette.transparent.unwrap_or(0);
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            let at = y as usize * page.width + x as usize;
            let px = match quick(&slots, &page.palette, view, x, y) {
                Some(px) => px,
                None => composite_view(&slots, &page.palette, view, x, y),
            };
            match px {
                Some(px) if indexed => {
                    let solid = px.index.is_some() || px.alpha >= 0.5;
                    if solid {
                        let i = px.index.unwrap_or_else(|| matcher.get_or_insert_with(|| Matcher::new(&page.palette)).index(px.rgb));
                        flat.index[at] = i;
                        flat.rgb[at] = match view.alone {
                            // One plane alone: white where its bit is set, black where it is clear.
                            Some(p) if (i >> p) & 1 == 1 => [255, 255, 255],
                            Some(_) => [0, 0, 0],
                            None => page.palette.get(i),
                        };
                        flat.alpha[at] = 255;
                    } else {
                        flat.index[at] = nothing;
                        flat.rgb[at] = [0, 0, 0];
                        flat.alpha[at] = 0;
                    }
                }
                Some(px) => {
                    flat.rgb[at] = px.rgb;
                    flat.alpha[at] = (px.alpha * 255.0).round() as u8;
                }
                None => {
                    if indexed {
                        flat.index[at] = nothing;
                    }
                    flat.rgb[at] = [0, 0, 0];
                    flat.alpha[at] = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::{Format, Kind};
    use crate::paint::page::{Ink, Props};

    /// A page of 4x1 with this palette; layers are given as lists of (index, mask) per pixel.
    fn page_with(colours: &[Rgb]) -> Page {
        let mut f = Format::custom(4, 1, colours.len());
        f.palette = colours.to_vec();
        f.depth = 8;
        f.fixed = false;
        Page::new(f)
    }

    fn put(p: &mut Page, layer: usize, x: i32, ink: Ink) {
        p.select_layer(layer);
        p.stroke("t", |p| p.plot(x, 0, ink));
    }

    fn props(p: &mut Page, at: usize, f: impl FnOnce(&mut Props)) {
        let mut pr = p.layers[at].props.clone();
        f(&mut pr);
        p.set_props(at, pr);
    }

    #[test]
    fn the_top_visible_pixel_wins_and_hidden_layers_are_skipped() {
        let mut p = page_with(&[[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        p.add_layer("a");
        p.add_layer("b");
        put(&mut p, 0, 0, Ink::Index(1));
        put(&mut p, 1, 0, Ink::Index(2));
        put(&mut p, 1, 1, Ink::Index(2));
        put(&mut p, 2, 0, Ink::Index(3));
        let f = p.flatten();
        assert_eq!(f.index, vec![3, 2, 0, 0]);
        props(&mut p, 2, |pr| pr.visible = false);
        assert_eq!(p.flatten().index, vec![2, 2, 0, 0]);
        props(&mut p, 1, |pr| pr.visible = false);
        assert_eq!(p.flatten().index, vec![1, 0, 0, 0]);
        // A clear pixel on top shows what's under it.
        assert_eq!(p.flatten().alpha, vec![255; 4]);
    }

    #[test]
    fn opacity_mixes_in_colour_and_goes_back_to_the_palette() {
        let mut p = page_with(&[[0, 0, 0], [255, 255, 255], [128, 128, 128], [255, 0, 0]]);
        p.add_layer("top");
        put(&mut p, 1, 0, Ink::Index(1));
        props(&mut p, 1, |pr| pr.opacity = 50);
        let f = p.flatten();
        // Half white over black is mid grey: palette entry 2.
        assert_eq!(f.index[0], 2);
        assert_eq!(f.rgb[0], [128, 128, 128]);
        assert_eq!(f.index[1], 0);
        props(&mut p, 1, |pr| pr.opacity = 100);
        assert_eq!(p.flatten().index[0], 1);
        props(&mut p, 1, |pr| pr.opacity = 0);
        assert_eq!(p.flatten().index[0], 0);
    }

    #[test]
    fn each_blend_mode_on_known_colours() {
        let b = [200, 100, 50];
        let s = [100, 200, 255];
        assert_eq!(Blend::Normal.mix(b, s), s);
        assert_eq!(Blend::Multiply.mix(b, s), [78, 78, 50]);
        assert_eq!(Blend::Screen.mix(b, s), [222, 222, 255]);
        assert_eq!(Blend::Darken.mix(b, s), [100, 100, 50]);
        assert_eq!(Blend::Lighten.mix(b, s), [200, 200, 255]);
        assert_eq!(Blend::Add.mix(b, s), [255, 255, 255]);
        assert_eq!(Blend::Difference.mix(b, s), [100, 100, 205]);
        // Overlay doubles Multiply where the backdrop is dark and Screen where it is light.
        assert_eq!(Blend::Overlay.mix([100, 100, 100], [100, 100, 100]), [78, 78, 78]);
        assert_eq!(Blend::Overlay.mix([200, 200, 200], [200, 200, 200]), [231, 231, 231]);
        // Black and white are the ends of each.
        assert_eq!(Blend::Multiply.mix([255, 255, 255], s), s);
        assert_eq!(Blend::Screen.mix([0, 0, 0], s), s);
    }

    #[test]
    fn blend_modes_work_in_layers_and_come_back_to_the_palette() {
        let mut p = page_with(&[[255, 255, 255], [128, 128, 128], [0, 0, 0], [255, 0, 0]]);
        p.add_layer("top");
        put(&mut p, 1, 0, Ink::Index(1));
        props(&mut p, 1, |pr| pr.blend = Blend::Multiply);
        // Grey over white multiplies to grey.
        assert_eq!(p.flatten().index[0], 1);
        props(&mut p, 1, |pr| pr.blend = Blend::Difference);
        // White less grey is grey too; grey less white at another place isn't painted.
        assert_eq!(p.flatten().index[0], 1);
        props(&mut p, 1, |pr| pr.blend = Blend::Darken);
        put(&mut p, 1, 1, Ink::Index(3));
        assert_eq!(p.flatten().index[1], 3);
        props(&mut p, 1, |pr| pr.blend = Blend::Multiply);
        // Red on white multiplied is red; on this page the nearest is red.
        assert_eq!(p.flatten().index[1], 3);
    }

    #[test]
    fn a_blend_over_nothing_is_the_layer_itself() {
        let mut p = page_with(&[[0, 0, 0], [10, 200, 30]]);
        p.add_layer("top");
        p.select_layer(0);
        p.clear_layer(None);
        put(&mut p, 1, 2, Ink::Index(1));
        props(&mut p, 1, |pr| pr.blend = Blend::Multiply);
        let f = p.flatten();
        assert_eq!((f.index[2], f.alpha[2], f.alpha[0]), (1, 255, 0));
        let rgba = f.rgba(None);
        assert_eq!(&rgba[8..12], &[10, 200, 30, 255]);
        assert_eq!(rgba[3], 0);
    }

    #[test]
    fn colour_pages_keep_their_colours() {
        let mut f = Format::custom(4, 1, 8);
        f.kind = Kind::TrueColour;
        let mut p = Page::new(f);
        p.add_layer("top");
        put(&mut p, 1, 0, Ink::Rgb([200, 100, 50]));
        props(&mut p, 1, |pr| pr.opacity = 50);
        let flat = p.flatten();
        assert!(flat.index.is_empty());
        assert_eq!(flat.rgb[0], [100, 50, 25]);
        assert_eq!(flat.alpha[0], 255);
    }

    #[test]
    fn the_transparent_index_is_clear_in_the_rgba() {
        let mut p = page_with(&[[0, 0, 0], [9, 9, 9]]);
        p.edit_palette("t", |pal| pal.transparent = Some(1));
        put(&mut p, 0, 0, Ink::Index(1));
        let rgba = p.flatten().rgba(p.palette.transparent);
        assert_eq!(rgba[3], 0);
        assert_eq!(rgba[7], 255);
    }

    #[test]
    fn a_rectangle_can_be_redone_alone() {
        let mut p = page_with(&[[0, 0, 0], [255, 0, 0]]);
        let mut flat = p.flatten();
        put(&mut p, 0, 2, Ink::Index(1));
        flatten_rect(&p, &mut flat, Rect::new(2, 0, 3, 1));
        assert_eq!(flat, p.flatten());
    }

    #[test]
    fn eight_layers_flatten_fast_enough_to_redo_each_frame() {
        let mut p = Page::new(Format::custom(320, 256, 32));
        for k in 0..7 {
            p.add_layer("l");
            let cur = p.current;
            p.stroke("fill", |p| {
                let rect = crate::paint::raster::rectangle((10 * k, 10 * k), (200 + 10 * k, 150 + 10 * k));
                p.plot_all(&rect.fill, Ink::Index(1 + k as u8));
            });
            props(&mut p, cur, |pr| {
                pr.opacity = 60 + 5 * k as u8;
                pr.blend = Blend::ALL[k as usize + 1];
            });
        }
        assert_eq!(p.layers.len(), 8);
        let start = std::time::Instant::now();
        let flat = flatten(&p);
        let took = start.elapsed();
        assert_eq!(flat.index.len(), 320 * 256);
        assert!(took.as_millis() < 1500, "{took:?}");
    }
}

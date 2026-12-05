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
}

//! A gradient written for the web and the tools that read it: CSS (`linear-gradient`, `radial-gradient`,
//! `conic-gradient`, the repeating ones), SVG, Tailwind, a colour scale as variables or data, and GIMP's gradient and
//! palette files. The colours come from `gradient::Gradient`, so what's written is what the Gradient maker shows.
//! No window code here.

use crate::gradient::{Ease, Gradient, Mix, Rgb, Stop};

/// Which CSS gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Linear,
    Radial,
    Conic,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Linear, Kind::Radial, Kind::Conic];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Linear => "Linear",
            Kind::Radial => "Radial",
            Kind::Conic => "Conic",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Linear => "linear",
            Kind::Radial => "radial",
            Kind::Conic => "conic",
        }
    }
}

/// The sides and corners a linear gradient can go `to`.
pub const SIDES: [&str; 8] = ["to top", "to top right", "to right", "to bottom right", "to bottom", "to bottom left", "to left", "to top left"];

/// The sizes a radial gradient's ending shape can have.
pub const SIZES: [&str; 4] = ["farthest-corner", "closest-corner", "farthest-side", "closest-side"];

#[derive(Clone, Debug, PartialEq)]
pub struct CssOptions {
    pub kind: Kind,
    pub repeating: bool,
    /// How much of the gradient a repeating one has in each repeat, as a percentage (the stops are squeezed into it).
    pub repeat: f32,
    /// A linear gradient's angle in degrees (CSS counts from the top, clockwise); used when `side` is None.
    pub angle: f32,
    /// A linear gradient's side or corner, from `SIDES`, instead of the angle.
    pub side: Option<usize>,
    pub circle: bool,
    pub size: usize,
    /// Where a radial or conic gradient is centred, as percentages.
    pub at: [f32; 2],
    /// A conic gradient's starting angle.
    pub from: f32,
    /// A fallback `background` in plain sRGB before the one with `in`, for browsers without it.
    pub fallback: bool,
    /// The mix and the easing written as extra stops, plain sRGB, so every browser shows the same.
    pub eased: bool,
    /// Extra stops in each gap when `eased`.
    pub steps: usize,
    /// Each stop's colour held as a band to the next.
    pub hard: bool,
}

impl Default for CssOptions {
    fn default() -> Self {
        CssOptions { kind: Kind::Linear, repeating: false, repeat: 25.0, angle: 90.0, side: None, circle: false, size: 0, at: [50.0, 50.0], from: 0.0, fallback: true, eased: false, steps: 8, hard: false }
    }
}

/// A colour as lower-case #rrggbb.
pub fn hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn number(v: f32) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn percent(v: f32) -> String {
    format!("{}%", number(v * 100.0))
}

/// The stops the gradient has once its easing, hints and mix are written out: each gap that isn't a plain sRGB mix
/// cut into `steps` pieces, the colours between worked out by the engine.
pub fn eased_stops(g: &Gradient, steps: usize) -> Vec<(f32, Rgb)> {
    let stops = g.sorted();
    let mut out: Vec<(f32, Rgb)> = Vec::new();
    for (i, stop) in stops.iter().enumerate() {
        out.push((stop.at, stop.rgb));
        if let Some(next) = stops.get(i + 1) {
            let plain = g.mix == Mix::Rgb && stop.ease == Ease::Linear && (stop.mid - 0.5).abs() < 1e-6;
            if !plain && steps > 1 {
                for k in 1..steps {
                    let share = k as f32 / steps as f32;
                    let at = stop.at + (next.at - stop.at) * share;
                    out.push((at, crate::gradient::to_rgb(g.colour_at(at))));
                }
            }
        }
    }
    out
}

/// Whether the gradient has something CSS can't say with colour stops alone: an ease, or (for a browser without `in`)
/// a mix other than sRGB.
pub fn needs_extra_stops(g: &Gradient) -> bool {
    g.stops.iter().any(|s| s.ease != Ease::Linear) || g.mix != Mix::Rgb
}

/// The stops' list as CSS writes it. `native` keeps the colour hints (the mix is the browser's); otherwise the
/// stops are the eased ones, with no hints.
fn stop_list(g: &Gradient, o: &CssOptions, native: bool) -> String {
    let scale = if o.repeating { o.repeat / 100.0 } else { 1.0 };
    let place = |at: f32| percent(at * scale);
    let mut parts: Vec<String> = Vec::new();
    if o.hard {
        let stops = g.sorted();
        for (i, stop) in stops.iter().enumerate() {
            let start = if i == 0 { 0.0 } else { stop.at };
            let end = stops.get(i + 1).map_or(1.0, |n| n.at);
            parts.push(format!("{} {} {}", hex(stop.rgb), place(start), place(end)));
        }
    } else if native {
        let stops = g.sorted();
        for (i, stop) in stops.iter().enumerate() {
            parts.push(format!("{} {}", hex(stop.rgb), place(stop.at)));
            if let Some(next) = stops.get(i + 1)
                && (stop.mid - 0.5).abs() > 1e-6
            {
                parts.push(place(stop.at + (next.at - stop.at) * stop.mid));
            }
        }
    } else {
        for (at, rgb) in eased_stops(g, o.steps) {
            parts.push(format!("{} {}", hex(rgb), place(at)));
        }
    }
    parts.join(", ")
}

/// What goes before the stops: direction or shape, and `in` the space.
fn head(o: &CssOptions, space: Option<&str>) -> String {
    let mut words: Vec<String> = Vec::new();
    match o.kind {
        Kind::Linear => match o.side {
            Some(i) => words.push(SIDES[i.min(SIDES.len() - 1)].to_string()),
            None => {
                if (o.angle - 180.0).abs() > 1e-6 || space.is_some() {
                    words.push(format!("{}deg", number(o.angle)));
                }
            }
        },
        Kind::Radial => {
            words.push(format!("{} {}", if o.circle { "circle" } else { "ellipse" }, SIZES[o.size.min(SIZES.len() - 1)]));
            words.push(format!("at {}% {}%", number(o.at[0]), number(o.at[1])));
        }
        Kind::Conic => {
            words.push(format!("from {}deg", number(o.from)));
            words.push(format!("at {}% {}%", number(o.at[0]), number(o.at[1])));
        }
    }
    if let Some(space) = space {
        words.push(format!("in {space}"));
    }
    words.join(" ")
}

fn one(o: &CssOptions, space: Option<&str>, stops: &str) -> String {
    let name = format!("{}{}-gradient", if o.repeating { "repeating-" } else { "" }, o.kind.key());
    let head = head(o, space);
    if head.is_empty() { format!("{name}({stops})") } else { format!("{name}({head}, {stops})") }
}

/// The CSS gradient as `background:` lines: the plain sRGB one first when the real one says `in` a space, then the real
/// one. With `eased`, a single sRGB one carrying the mix and the easing as stops.
pub fn css(g: &Gradient, o: &CssOptions) -> String {
    if g.stops.is_empty() {
        return String::new();
    }
    if o.eased && !o.hard {
        return format!("background: {};", one(o, None, &stop_list(g, o, false)));
    }
    let srgb = Gradient { mix: Mix::Rgb, ..g.clone() };
    let plain = format!("background: {};", one(o, None, &stop_list(&srgb, o, true)));
    if g.mix == Mix::Rgb || o.hard {
        return plain;
    }
    let real = format!("background: {};", one(o, Some(g.mix.css()), &stop_list(g, o, true)));
    if o.fallback { format!("{plain}\n{real}") } else { real }
}

/// Notes on what the settings leave out, for the window to show.
pub fn css_notes(g: &Gradient, o: &CssOptions) -> Vec<&'static str> {
    let mut notes = Vec::new();
    if !o.eased && g.stops.iter().any(|s| s.ease != Ease::Linear) {
        notes.push("CSS has no easing between stops: turn on Eased stops to write it as extra stops.");
    }
    if o.eased && o.hard {
        notes.push("Hard stops are bands, so there's nothing to ease.");
    }
    if o.kind == Kind::Conic && o.repeating {
        notes.push("A repeating conic gradient repeats round the circle.");
    }
    notes
}

/// SVG's gradient. SVG has no colour hints or mix spaces, so anything but plain sRGB goes in as extra stops.
pub fn svg(g: &Gradient, o: &CssOptions, id: &str) -> String {
    let stops: Vec<(f32, Rgb)> = if needs_extra_stops(g) || g.stops.iter().any(|s| (s.mid - 0.5).abs() > 1e-6) { eased_stops(g, o.steps.max(2)) } else { g.sorted().iter().map(|s| (s.at, s.rgb)).collect() };
    let mut out = String::new();
    match o.kind {
        Kind::Radial => out.push_str(&format!("<radialGradient id=\"{id}\" cx=\"{}%\" cy=\"{}%\" r=\"50%\">\n", number(o.at[0]), number(o.at[1]))),
        _ => {
            // CSS's angle: 0 is up, 90 is right.
            let (sin, cos) = o.angle.to_radians().sin_cos();
            let (dx, dy) = (sin * 0.5, -cos * 0.5);
            let p = |v: f32| number((v * 100.0 * 1000.0).round() / 1000.0);
            out.push_str(&format!("<linearGradient id=\"{id}\" x1=\"{}%\" y1=\"{}%\" x2=\"{}%\" y2=\"{}%\">\n", p(0.5 - dx), p(0.5 - dy), p(0.5 + dx), p(0.5 + dy)));
        }
    }
    for (at, rgb) in stops {
        out.push_str(&format!("  <stop offset=\"{}\" stop-color=\"{}\"/>\n", percent(at), hex(rgb)));
    }
    out.push_str(if o.kind == Kind::Radial { "</radialGradient>" } else { "</linearGradient>" });
    out
}

/// Which of Tailwind's eight directions an angle is nearest.
fn tailwind_side(angle: f32) -> &'static str {
    const SIDES: [&str; 8] = ["t", "tr", "r", "br", "b", "bl", "l", "tl"];
    SIDES[((angle.rem_euclid(360.0) / 45.0).round() as usize) % 8]
}

/// Tailwind's classes: `from-[…] via-[…] to-[…]` for up to three stops (v3: `bg-gradient-to-r`; v4: `bg-linear-to-r`,
/// with `/oklch` for the space), and an arbitrary `bg-[…]` for more, which Tailwind has no classes for.
pub fn tailwind(g: &Gradient, o: &CssOptions, v4: bool) -> String {
    let stops = g.sorted();
    if stops.len() > 3 || (stops.len() > 1 && o.kind != Kind::Linear && !v4) {
        let value = css(&Gradient { mix: Mix::Rgb, ..g.clone() }, &CssOptions { eased: needs_extra_stops(g), fallback: false, ..o.clone() });
        let inner = value.trim_start_matches("background: ").trim_end_matches(';').replace(' ', "_");
        return format!("bg-[image:{inner}]");
    }
    let class = if v4 {
        let space = match g.mix {
            Mix::Rgb => String::new(),
            Mix::Linear => "/srgb-linear".into(),
            Mix::Oklab => "/oklab".into(),
            Mix::Oklch => "/oklch".into(),
            Mix::HslShort => "/hsl".into(),
            Mix::HslLong => "/hsl/longer".into(),
        };
        match o.kind {
            Kind::Linear => match o.side {
                Some(_) => format!("bg-linear-to-{}{space}", tailwind_side(side_angle(o))),
                None => format!("bg-linear-{}{space}", number(o.angle)),
            },
            Kind::Radial => format!("bg-radial{space}"),
            Kind::Conic => format!("bg-conic{space}"),
        }
    } else {
        format!("bg-gradient-to-{}", tailwind_side(side_angle(o)))
    };
    let names: Vec<&str> = match stops.len() {
        0 => return String::new(),
        1 => vec!["from"],
        2 => vec!["from", "to"],
        _ => vec!["from", "via", "to"],
    };
    let mut classes = vec![class];
    for (name, stop) in names.iter().zip(&stops) {
        classes.push(format!("{name}-[{}]", hex(stop.rgb)));
        let at = stop.at * 100.0;
        let default = match *name {
            "from" => 0.0,
            "to" => 100.0,
            _ => 50.0,
        };
        if (at - default).abs() > 0.05 {
            classes.push(format!("{name}-{}%", number(at)));
        }
    }
    classes.join(" ")
}

fn side_angle(o: &CssOptions) -> f32 {
    match o.side {
        Some(i) => [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0][i.min(7)],
        None => o.angle,
    }
}

/// How a colour scale is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Scale {
    /// `--name-1: #…;`
    #[default]
    Variables,
    /// `$name-1: #…;`
    Scss,
    /// `["#…", …]`
    Json,
    /// Tailwind's 50 to 950 in a `colors` object (eleven steps).
    Tailwind,
}

impl Scale {
    pub const ALL: [Scale; 4] = [Scale::Variables, Scale::Scss, Scale::Json, Scale::Tailwind];

    pub fn name(self) -> &'static str {
        match self {
            Scale::Variables => "CSS custom properties",
            Scale::Scss => "SCSS variables",
            Scale::Json => "JSON array",
            Scale::Tailwind => "Tailwind colours (50 to 950)",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Scale::Variables => "vars",
            Scale::Scss => "scss",
            Scale::Json => "json",
            Scale::Tailwind => "tailwind",
        }
    }

    pub fn from_key(key: &str) -> Option<Scale> {
        Scale::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// Tailwind's shade names, light to dark.
pub const SHADES: [u16; 11] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];

/// The steps of a scale: Tailwind's has its eleven; the others as many as asked.
pub fn scale_steps(scale: Scale, steps: usize) -> usize {
    if scale == Scale::Tailwind { SHADES.len() } else { steps.clamp(1, 256) }
}

/// A scale of colours (already worked out, `scale_steps` of them) written out.
pub fn scale(colours: &[Rgb], form: Scale, name: &str) -> String {
    let name: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let name = if name.is_empty() { "gradient".to_string() } else { name };
    match form {
        Scale::Variables => {
            let mut out = String::from(":root {\n");
            for (i, c) in colours.iter().enumerate() {
                out.push_str(&format!("  --{name}-{}: {};\n", i + 1, hex(*c)));
            }
            out.push('}');
            out
        }
        Scale::Scss => colours.iter().enumerate().map(|(i, c)| format!("${name}-{}: {};", i + 1, hex(*c))).collect::<Vec<_>>().join("\n"),
        Scale::Json => format!("[{}]", colours.iter().map(|c| format!("\"{}\"", hex(*c))).collect::<Vec<_>>().join(", ")),
        Scale::Tailwind => {
            let mut out = format!("colors: {{\n  '{name}': {{\n");
            for (shade, c) in SHADES.iter().zip(colours) {
                out.push_str(&format!("    {shade}: '{}',\n", hex(*c)));
            }
            out.push_str("  },\n}");
            out
        }
    }
}

/// GIMP's gradient file. Each gap becomes straight segments (cut into 16 where the mix, the easing or a hint means the
/// colours between aren't a straight line), so the file has the colours the Gradient maker shows.
pub fn ggr(g: &Gradient, name: &str) -> String {
    let stops = g.sorted();
    let mut segments: Vec<(f32, f32, Rgb, Rgb)> = Vec::new();
    let flat = |s: &Stop| g.mix == Mix::Rgb && s.ease == Ease::Linear && (s.mid - 0.5).abs() < 1e-6;
    let at = |t: f32| crate::gradient::to_rgb(g.colour_at(t));
    if let Some(first) = stops.first()
        && first.at > 0.0
    {
        segments.push((0.0, first.at, first.rgb, first.rgb));
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let pieces = if flat(&a) { 1 } else { 16 };
        for k in 0..pieces {
            let (s, e) = (a.at + (b.at - a.at) * k as f32 / pieces as f32, a.at + (b.at - a.at) * (k + 1) as f32 / pieces as f32);
            segments.push((s, e, if k == 0 { a.rgb } else { at(s) }, if k + 1 == pieces { b.rgb } else { at(e) }));
        }
    }
    if let Some(last) = stops.last()
        && last.at < 1.0
    {
        segments.push((last.at, 1.0, last.rgb, last.rgb));
    }
    let name = name.trim();
    let mut out = format!("GIMP Gradient\nName: {}\n{}\n", if name.is_empty() { "Gradient" } else { name }, segments.len());
    let f = |v: u8| format!("{:.6}", f32::from(v) / 255.0);
    for (s, e, c1, c2) in segments {
        out.push_str(&format!("{s:.6} {:.6} {e:.6} {} {} {} 1.000000 {} {} {} 1.000000 0 0 0 0\n", (s + e) / 2.0, f(c1[0]), f(c1[1]), f(c1[2]), f(c2[0]), f(c2[1]), f(c2[2])));
    }
    out
}

/// GIMP's palette file (`.gpl`): the colours, numbered.
pub fn gpl(colours: &[Rgb], name: &str) -> String {
    let name = name.trim();
    let mut out = format!("GIMP Palette\nName: {}\nColumns: 0\n#\n", if name.is_empty() { "Gradient" } else { name });
    for (i, c) in colours.iter().enumerate() {
        out.push_str(&format!("{:3} {:3} {:3}\tColour {}\n", c[0], c[1], c[2], i + 1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gradient::Stop;

    fn rb(mix: Mix) -> Gradient {
        Gradient::new(vec![Stop::new(0.0, [255, 0, 0]), Stop::new(1.0, [0, 0, 255])], mix)
    }

    #[test]
    fn a_linear_gradient_in_oklch_has_its_srgb_fallback_before_it() {
        let text = css(&rb(Mix::Oklch), &CssOptions::default());
        assert_eq!(text, "background: linear-gradient(90deg, #ff0000 0%, #0000ff 100%);\nbackground: linear-gradient(90deg in oklch, #ff0000 0%, #0000ff 100%);");
        let plain = css(&rb(Mix::Rgb), &CssOptions { angle: 180.0, ..Default::default() });
        assert_eq!(plain, "background: linear-gradient(#ff0000 0%, #0000ff 100%);");
        let none = css(&rb(Mix::HslLong), &CssOptions { fallback: false, side: Some(2), ..Default::default() });
        assert_eq!(none, "background: linear-gradient(to right in hsl longer hue, #ff0000 0%, #0000ff 100%);");
    }

    #[test]
    fn radial_conic_and_repeating_forms() {
        let radial = css(&rb(Mix::Rgb), &CssOptions { kind: Kind::Radial, circle: true, size: 3, at: [30.0, 40.0], ..Default::default() });
        assert_eq!(radial, "background: radial-gradient(circle closest-side at 30% 40%, #ff0000 0%, #0000ff 100%);");
        let conic = css(&rb(Mix::Oklab), &CssOptions { kind: Kind::Conic, from: 45.0, fallback: false, ..Default::default() });
        assert_eq!(conic, "background: conic-gradient(from 45deg at 50% 50% in oklab, #ff0000 0%, #0000ff 100%);");
        let repeating = css(&rb(Mix::Rgb), &CssOptions { repeating: true, repeat: 20.0, ..Default::default() });
        assert_eq!(repeating, "background: repeating-linear-gradient(90deg, #ff0000 0%, #0000ff 20%);");
    }

    #[test]
    fn hints_are_written_as_colour_hints() {
        let mut g = rb(Mix::Rgb);
        g.stops[0].mid = 0.25;
        assert_eq!(css(&g, &CssOptions { angle: 180.0, ..Default::default() }), "background: linear-gradient(#ff0000 0%, 25%, #0000ff 100%);");
    }

    #[test]
    fn eased_stops_carry_the_mix_and_easing_in_srgb() {
        let mut g = rb(Mix::Oklab);
        g.stops[0].ease = Ease::In;
        let text = css(&g, &CssOptions { eased: true, steps: 4, ..Default::default() });
        assert!(!text.contains(" in ") && !text.contains('\n'), "{text}");
        assert_eq!(text.matches('#').count(), 5, "{text}");
        let stops = eased_stops(&g, 4);
        assert_eq!(stops.len(), 5);
        // Ease in: well short of half way a quarter of the way along, so the red stays.
        assert!(stops[1].1[0] > 200 && stops[1].1[2] < 80, "{stops:?}");
        assert_eq!((stops[0].1, stops[4].1), ([255, 0, 0], [0, 0, 255]));
        // A plain sRGB gradient needs no extra.
        assert_eq!(eased_stops(&rb(Mix::Rgb), 4).len(), 2);
    }

    #[test]
    fn hard_stops_are_bands() {
        let g = Gradient::new(vec![Stop::new(0.0, [255, 0, 0]), Stop::new(0.5, [0, 255, 0]), Stop::new(1.0, [0, 0, 255])], Mix::Oklab);
        assert_eq!(css(&g, &CssOptions { hard: true, angle: 180.0, ..Default::default() }), "background: linear-gradient(#ff0000 0% 50%, #00ff00 50% 100%, #0000ff 100% 100%);");
    }

    #[test]
    fn svg_and_tailwind() {
        let g = Gradient::new(vec![Stop::new(0.0, [255, 0, 0]), Stop::new(0.4, [0, 255, 0]), Stop::new(1.0, [0, 0, 255])], Mix::Rgb);
        let svg = svg(&g, &CssOptions::default(), "g");
        assert!(svg.starts_with("<linearGradient id=\"g\" x1=\"0%\" y1=\"50%\" x2=\"100%\" y2=\"50%\">"), "{svg}");
        assert!(svg.contains("<stop offset=\"40%\" stop-color=\"#00ff00\"/>") && svg.ends_with("</linearGradient>"));
        assert_eq!(tailwind(&g, &CssOptions { side: Some(2), ..Default::default() }, false), "bg-gradient-to-r from-[#ff0000] via-[#00ff00] via-40% to-[#0000ff]");
        assert_eq!(tailwind(&g, &CssOptions { angle: 45.0, ..Default::default() }, true), "bg-linear-45 from-[#ff0000] via-[#00ff00] via-40% to-[#0000ff]");
        let oklch = Gradient { mix: Mix::Oklch, ..g.clone() };
        assert_eq!(tailwind(&oklch, &CssOptions { side: Some(2), ..Default::default() }, true), "bg-linear-to-r/oklch from-[#ff0000] via-[#00ff00] via-40% to-[#0000ff]");
        let four = Gradient { stops: vec![Stop::new(0.0, [0; 3]), Stop::new(0.3, [1; 3]), Stop::new(0.6, [2; 3]), Stop::new(1.0, [3; 3])], mix: Mix::Rgb };
        assert!(tailwind(&four, &CssOptions::default(), false).starts_with("bg-[image:linear-gradient(90deg,_#000000_0%"));
    }

    #[test]
    fn a_colour_scale_in_each_form() {
        let colours = [[255, 0, 0], [0, 0, 255]];
        assert_eq!(scale(&colours, Scale::Variables, "brand"), ":root {\n  --brand-1: #ff0000;\n  --brand-2: #0000ff;\n}");
        assert_eq!(scale(&colours, Scale::Scss, "brand"), "$brand-1: #ff0000;\n$brand-2: #0000ff;");
        assert_eq!(scale(&colours, Scale::Json, ""), "[\"#ff0000\", \"#0000ff\"]");
        let eleven: Vec<Rgb> = (0..11).map(|i| [i * 20, 0, 0]).collect();
        let tw = scale(&eleven, Scale::Tailwind, "my brand");
        assert!(tw.contains("'my-brand': {") && tw.contains("    50: '#000000',") && tw.contains("    950: '#c80000',"), "{tw}");
        assert_eq!(scale_steps(Scale::Tailwind, 5), 11);
    }

    #[test]
    fn gimp_files() {
        let text = ggr(&rb(Mix::Rgb), "Red to blue");
        assert_eq!(text, "GIMP Gradient\nName: Red to blue\n1\n0.000000 0.500000 1.000000 1.000000 0.000000 0.000000 1.000000 0.000000 0.000000 1.000000 1.000000 0 0 0 0\n");
        let curved = ggr(&rb(Mix::Oklab), "");
        assert_eq!(curved.lines().nth(2), Some("16"));
        assert_eq!(gpl(&[[255, 0, 8]], "x"), "GIMP Palette\nName: x\nColumns: 0\n#\n255   0   8\tColour 1\n");
    }
}

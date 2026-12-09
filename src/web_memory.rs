//! What the web tools' windows remember between runs (the shadow layers, the easing curve, units, palette choices, the
//! regular expression tester's text and flags). It is kept in `web-tools.txt` beside the settings, not in the settings
//! file: an older Limoniter once rewrote the settings and dropped what it didn't know, and a side file is left alone.
//!
//! The file is a line for each thing, `name`, a tab, then its value with tabs, new lines and backslashes written as
//! `\t`, `\n` and `\\`. A name or value this version can't read is ignored (the tool then starts as it always did),
//! and names it doesn't know are kept, so a newer version's notes survive an older one.

use crate::colour_picker::Rgb;
use crate::css_easing::{Bezier, Jump};
use crate::css_palette::Harmony;
use crate::css_shadow::{Kind, Layer};
use crate::css_units::{Context, Unit};
use crate::gradient_css::Scale;
use crate::web_tools_ui::{EasingOut, EasingTool, Mode, PaletteTool, ShadowOut, ShadowTool, UnitsTool};
use std::collections::BTreeMap;

/// The longest text kept for a value, so a huge sample isn't written out on every change.
const MOST_TEXT: usize = 20_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    entries: BTreeMap<String, String>,
    /// Something has changed since it was read or written.
    changed: bool,
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

impl Memory {
    pub fn parse(text: &str) -> Memory {
        let entries = text.lines().filter_map(|line| line.split_once('\t')).map(|(name, value)| (name.to_string(), unescape(value))).collect();
        Memory { entries, changed: false }
    }

    pub fn text(&self) -> String {
        self.entries.iter().map(|(name, value)| format!("{name}\t{}\n", escape(value))).collect()
    }

    fn file() -> Option<std::path::PathBuf> {
        Some(crate::settings::data_folder()?.join("web-tools.txt"))
    }

    pub fn load() -> Memory {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Memory::default, |t| Memory::parse(&t))
    }

    /// Writes the file if anything has changed since.
    pub fn save_if_changed(&mut self) {
        if !self.changed {
            return;
        }
        self.changed = false;
        if let Some(file) = Self::file() {
            let _ = std::fs::write(file, self.text());
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries.get(name).map(String::as_str)
    }

    pub fn set(&mut self, name: &str, value: String) {
        if self.entries.get(name) != Some(&value) {
            self.entries.insert(name.to_string(), value);
            self.changed = true;
        }
    }

    fn number<T: std::str::FromStr>(&self, name: &str) -> Option<T> {
        self.get(name)?.trim().parse().ok()
    }

    fn flag(&self, name: &str) -> Option<bool> {
        self.get(name).map(|v| v == "1")
    }
}

fn one_of<T: Copy>(memory: &Memory, name: &str, all: &[(T, &str)]) -> Option<T> {
    let wanted = memory.get(name)?;
    all.iter().find(|(_, word)| *word == wanted).map(|(value, _)| *value)
}

fn word_of<T: Copy + PartialEq>(value: T, all: &[(T, &str)]) -> String {
    all.iter().find(|(v, _)| *v == value).map_or("", |(_, word)| word).to_string()
}

const KINDS: [(Kind, &str); 2] = [(Kind::Box, "box"), (Kind::Text, "text")];
const SHADOW_OUTS: [(ShadowOut, &str); 3] = [(ShadowOut::Css, "css"), (ShadowOut::Tailwind, "tailwind"), (ShadowOut::Svg, "svg")];
const MODES: [(Mode, &str); 3] = [(Mode::Bezier, "bezier"), (Mode::Steps, "steps"), (Mode::Linear, "linear")];
const EASING_OUTS: [(EasingOut, &str); 3] = [(EasingOut::Css, "css"), (EasingOut::Keyframes, "keyframes"), (EasingOut::Table, "table")];
const SCALES: [(Scale, &str); 4] = [(Scale::Variables, "variables"), (Scale::Scss, "scss"), (Scale::Json, "json"), (Scale::Tailwind, "tailwind")];

fn rgb_text(rgb: Rgb) -> String {
    format!("{},{},{}", rgb[0], rgb[1], rgb[2])
}

fn read_rgb(text: &str) -> Option<Rgb> {
    let parts: Vec<u8> = text.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    <[u8; 3]>::try_from(parts).ok()
}

/// A number, only if it is a finite one in range.
fn finite(text: &str, low: f32, high: f32) -> Option<f32> {
    text.trim().parse::<f32>().ok().filter(|v| v.is_finite() && (low..=high).contains(v))
}

fn layers_text(layers: &[Layer]) -> String {
    layers.iter().map(|l| format!("{},{},{},{},{},{}", l.x, l.y, l.blur, l.spread, rgb_text(l.rgb), l.alpha) + if l.inset { ",i" } else { "" }).collect::<Vec<_>>().join(";")
}

fn read_layers(text: &str) -> Option<Vec<Layer>> {
    let mut layers = Vec::new();
    for part in text.split(';').filter(|p| !p.is_empty()) {
        let f: Vec<&str> = part.split(',').collect();
        if f.len() < 8 {
            return None;
        }
        layers.push(Layer {
            x: finite(f[0], -200.0, 200.0)?,
            y: finite(f[1], -200.0, 200.0)?,
            blur: finite(f[2], 0.0, 200.0)?,
            spread: finite(f[3], -200.0, 200.0)?,
            rgb: read_rgb(&f[4..7].join(","))?,
            alpha: f[7].trim().parse().ok()?,
            inset: f.get(8) == Some(&"i"),
        });
    }
    (layers.len() <= 16).then_some(layers)
}

impl ShadowTool {
    pub fn remember(&self, memory: &mut Memory) {
        memory.set("shadow.kind", word_of(self.kind, &KINDS));
        memory.set("shadow.layers", layers_text(&self.layers));
        memory.set("shadow.background", rgb_text(self.background));
        memory.set("shadow.element", rgb_text(self.element));
        memory.set("shadow.sample", self.sample.chars().take(200).collect());
        memory.set("shadow.out", word_of(self.out, &SHADOW_OUTS));
        memory.set("shadow.selected", self.selected.to_string());
    }

    pub fn recalled(memory: &Memory) -> ShadowTool {
        let mut t = ShadowTool::default();
        t.kind = one_of(memory, "shadow.kind", &KINDS).unwrap_or(t.kind);
        if let Some(layers) = memory.get("shadow.layers").and_then(read_layers) {
            t.layers = layers;
        }
        t.background = memory.get("shadow.background").and_then(read_rgb).unwrap_or(t.background);
        t.element = memory.get("shadow.element").and_then(read_rgb).unwrap_or(t.element);
        if let Some(sample) = memory.get("shadow.sample").filter(|s| !s.is_empty()) {
            t.sample = sample.to_string();
        }
        t.out = one_of(memory, "shadow.out", &SHADOW_OUTS).unwrap_or(t.out);
        t.selected = memory.number::<usize>("shadow.selected").unwrap_or(0).min(t.layers.len().saturating_sub(1));
        t
    }
}

fn points_text(points: &[(f64, f64)]) -> String {
    points.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(";")
}

fn read_points(text: &str) -> Option<Vec<(f64, f64)>> {
    let points: Vec<(f64, f64)> = text
        .split(';')
        .map(|p| {
            let (x, y) = p.split_once(',')?;
            Some((x.trim().parse::<f64>().ok().filter(|v| v.is_finite())?, y.trim().parse::<f64>().ok().filter(|v| v.is_finite())?))
        })
        .collect::<Option<_>>()?;
    // A curve needs two points, in order of time, and no more than it is kept to.
    (points.len() >= 2 && points.len() <= crate::css_easing::MOST_POINTS && points.windows(2).all(|w| w[0].0 <= w[1].0)).then_some(points)
}

impl EasingTool {
    pub fn remember(&self, memory: &mut Memory) {
        memory.set("easing.mode", word_of(self.mode, &MODES));
        memory.set("easing.bezier", format!("{},{},{},{}", self.bezier.x1, self.bezier.y1, self.bezier.x2, self.bezier.y2));
        memory.set("easing.steps", self.steps.to_string());
        memory.set("easing.jump", self.jump.word().to_string());
        memory.set("easing.points", points_text(&self.points));
        memory.set("easing.sample_count", self.sample_count.to_string());
        memory.set("easing.millis", self.millis.to_string());
        memory.set("easing.name", self.name.chars().take(100).collect());
        memory.set("easing.out", word_of(self.out, &EASING_OUTS));
        memory.set("easing.entries", self.entries.to_string());
        memory.set("easing.top", self.top.to_string());
    }

    pub fn recalled(memory: &Memory) -> EasingTool {
        let mut t = EasingTool::default();
        t.mode = one_of(memory, "easing.mode", &MODES).unwrap_or(t.mode);
        if let Some(v) = memory.get("easing.bezier").map(|b| b.split(',').map(|n| n.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect::<Vec<_>>())
            && let [Some(x1), Some(y1), Some(x2), Some(y2)] = v[..]
        {
            t.bezier = Bezier { x1, y1, x2, y2 }.clamped();
        }
        t.steps = memory.number::<u32>("easing.steps").filter(|n| (1..=64).contains(n)).unwrap_or(t.steps);
        t.jump = Jump::ALL.into_iter().find(|j| Some(j.word()) == memory.get("easing.jump")).unwrap_or(t.jump);
        if let Some(points) = memory.get("easing.points").and_then(read_points) {
            t.points = points;
        }
        t.sample_count = memory.number::<usize>("easing.sample_count").filter(|n| (2..=64).contains(n)).unwrap_or(t.sample_count);
        t.millis = memory.number::<u32>("easing.millis").filter(|n| (50..=10_000).contains(n)).unwrap_or(t.millis);
        if let Some(name) = memory.get("easing.name").filter(|n| !n.is_empty()) {
            t.name = name.to_string();
        }
        t.out = one_of(memory, "easing.out", &EASING_OUTS).unwrap_or(t.out);
        t.entries = memory.number::<usize>("easing.entries").filter(|n| (2..=4096).contains(n)).unwrap_or(t.entries);
        t.top = memory.number::<i64>("easing.top").filter(|n| (1..=65535).contains(n)).unwrap_or(t.top);
        t
    }
}

impl UnitsTool {
    pub fn remember(&self, memory: &mut Memory) {
        memory.set("units.input", self.input.chars().take(100).collect());
        memory.set("units.unit", self.unit.word().to_string());
        let c = self.context;
        memory.set("units.context", format!("{},{},{},{}", c.root, c.parent, c.width, c.height));
    }

    pub fn recalled(memory: &Memory) -> UnitsTool {
        let mut t = UnitsTool::default();
        if let Some(input) = memory.get("units.input").filter(|i| !i.trim().is_empty()) {
            t.input = input.to_string();
        }
        t.unit = memory.get("units.unit").and_then(Unit::from_word).unwrap_or(t.unit);
        if let Some(v) = memory.get("units.context").map(|c| c.split(',').map(|n| n.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect::<Vec<_>>())
            && let [Some(root), Some(parent), Some(width), Some(height)] = v[..]
        {
            t.context = Context { root: root.clamp(1.0, 200.0), parent: parent.clamp(1.0, 400.0), width: width.clamp(100.0, 10_000.0), height: height.clamp(100.0, 10_000.0) };
        }
        t
    }
}

impl PaletteTool {
    pub fn remember(&self, memory: &mut Memory) {
        memory.set("palette.base", rgb_text(self.base));
        memory.set("palette.harmony", self.harmony.name().to_string());
        memory.set("palette.steps", self.steps.to_string());
        memory.set("palette.form", word_of(self.form, &SCALES));
        memory.set("palette.name", self.name.chars().take(100).collect());
    }

    pub fn recalled(memory: &Memory) -> PaletteTool {
        let mut t = PaletteTool::default();
        if let Some(base) = memory.get("palette.base").and_then(read_rgb) {
            t.set_base(base);
        }
        t.harmony = Harmony::ALL.into_iter().find(|h| Some(h.name()) == memory.get("palette.harmony")).unwrap_or(t.harmony);
        t.steps = memory.number::<usize>("palette.steps").filter(|n| (2..=32).contains(n)).unwrap_or(t.steps);
        t.form = one_of(memory, "palette.form", &SCALES).unwrap_or(t.form);
        if let Some(name) = memory.get("palette.name").filter(|n| !n.is_empty()) {
            t.name = name.to_string();
        }
        t
    }
}

impl crate::regex_tester::Tester {
    pub fn remember(&self, memory: &mut Memory) {
        memory.set("regex.pattern", self.pattern.chars().take(2000).collect());
        memory.set("regex.ignore_case", u8::from(self.ignore_case).to_string());
        memory.set("regex.multi_line", u8::from(self.multi_line).to_string());
        memory.set("regex.dot_all", u8::from(self.dot_all).to_string());
        memory.set("regex.replacement", self.replacement.chars().take(2000).collect());
        // A very large sample isn't kept: it would be written out at every change.
        memory.set("regex.text", if self.text.len() <= MOST_TEXT { self.text.clone() } else { String::new() });
    }

    pub fn recalled(memory: &Memory) -> crate::regex_tester::Tester {
        crate::regex_tester::Tester {
            pattern: memory.get("regex.pattern").unwrap_or("").to_string(),
            ignore_case: memory.flag("regex.ignore_case").unwrap_or(false),
            multi_line: memory.flag("regex.multi_line").unwrap_or(false),
            dot_all: memory.flag("regex.dot_all").unwrap_or(false),
            replacement: memory.get("regex.replacement").unwrap_or("").to_string(),
            text: memory.get("regex.text").unwrap_or("").to_string(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn the_file_round_trips_odd_text() {
        let mut m = Memory::default();
        m.set("a", "one\ttwo\nthree \\ four\r".into());
        m.set("b", String::new());
        let again = Memory::parse(&m.text());
        assert_eq!(again.get("a"), Some("one\ttwo\nthree \\ four\r"));
        assert_eq!(again.get("b"), Some(""));
        // Names this version doesn't use stay when it writes the file again.
        let mut kept = Memory::parse("future.thing\t42\nshadow.kind\ttext\n");
        kept.set("shadow.kind", "box".into());
        assert!(kept.text().contains("future.thing\t42\n"));
    }

    #[test]
    fn it_is_only_written_when_something_changed() {
        let mut m = Memory::parse("a\t1\n");
        assert!(!m.changed);
        m.set("a", "1".into());
        assert!(!m.changed);
        m.set("a", "2".into());
        assert!(m.changed);
    }

    #[test]
    fn the_shadow_builder_comes_back_as_it_was() {
        let mut t = ShadowTool::default();
        t.kind = Kind::Text;
        t.layers = vec![Layer { x: -3.5, y: 8.0, blur: 12.0, spread: 2.0, rgb: [1, 2, 3], alpha: 77, inset: true }, Layer::new(0.0, 1.0, 2.0, 0.0, [255, 0, 9], 255)];
        t.background = [10, 20, 30];
        t.element = [200, 210, 220];
        t.sample = "Tab\tbed".into();
        t.out = ShadowOut::Svg;
        t.selected = 1;
        let mut m = Memory::default();
        t.remember(&mut m);
        let back = ShadowTool::recalled(&Memory::parse(&m.text()));
        assert_eq!((back.kind, back.layers, back.background, back.element, back.sample, back.out, back.selected), (t.kind, t.layers, t.background, t.element, t.sample, t.out, 1));
    }

    #[test]
    fn the_easing_curve_comes_back_as_it_was() {
        let mut t = EasingTool::default();
        t.mode = Mode::Linear;
        t.bezier = Bezier { x1: 0.1, y1: -0.3, x2: 0.7, y2: 1.4 };
        t.steps = 9;
        t.jump = Jump::Both;
        t.points = vec![(0.0, 0.0), (0.33, 1.25), (1.0, 1.0)];
        t.millis = 800;
        t.name = "slide".into();
        t.out = EasingOut::Table;
        t.entries = 128;
        t.top = 1000;
        let mut m = Memory::default();
        t.remember(&mut m);
        let b = EasingTool::recalled(&Memory::parse(&m.text()));
        assert_eq!((b.mode, b.bezier, b.steps, b.jump, b.points.clone(), b.millis, b.name.clone(), b.out, b.entries, b.top), (t.mode, t.bezier, 9, Jump::Both, t.points.clone(), 800, "slide".to_string(), EasingOut::Table, 128, 1000));
    }

    #[test]
    fn units_palette_and_the_pattern_come_back() {
        let mut u = UnitsTool::default();
        u.input = "2.5rem".into();
        u.unit = Unit::Pt;
        u.context = Context { root: 10.0, parent: 20.0, width: 800.0, height: 600.0 };
        let mut p = PaletteTool::default();
        p.set_base([9, 8, 7]);
        p.harmony = Harmony::Tones;
        p.steps = 5;
        p.form = Scale::Tailwind;
        p.name = "sea".into();
        let mut r = crate::regex_tester::Tester::default();
        r.pattern = r"(\d+)\t".into();
        r.ignore_case = true;
        r.dot_all = true;
        r.text = "a1\n\tb22\n".into();
        r.replacement = "$1".into();
        let mut m = Memory::default();
        u.remember(&mut m);
        p.remember(&mut m);
        r.remember(&mut m);
        let m = Memory::parse(&m.text());
        let (u2, p2, r2) = (UnitsTool::recalled(&m), PaletteTool::recalled(&m), crate::regex_tester::Tester::recalled(&m));
        assert_eq!((u2.input.as_str(), u2.unit, u2.context), ("2.5rem", Unit::Pt, u.context));
        assert_eq!((p2.base, p2.hex.as_str(), p2.harmony, p2.steps, p2.form, p2.name.as_str()), ([9, 8, 7], "#090807", Harmony::Tones, 5, Scale::Tailwind, "sea"));
        assert_eq!((r2.pattern.as_str(), r2.ignore_case, r2.multi_line, r2.dot_all, r2.text.as_str(), r2.replacement.as_str()), (r"(\d+)\t", true, false, true, "a1\n\tb22\n", "$1"));
    }

    #[test]
    fn nonsense_in_the_file_leaves_the_tools_as_they_start() {
        let m = Memory::parse("shadow.layers\t1,2,x\nshadow.kind\twobbly\neasing.points\t0,0\neasing.millis\t999999\nunits.context\t1,2\npalette.base\t300,0,0\nregex.ignore_case\tmaybe\n");
        let s = ShadowTool::recalled(&m);
        assert_eq!((s.layers, s.kind), (ShadowTool::default().layers, Kind::Box));
        let e = EasingTool::recalled(&m);
        assert_eq!((e.points, e.millis), (EasingTool::default().points, 1200));
        assert_eq!(UnitsTool::recalled(&m).context, Context::default());
        assert_eq!(PaletteTool::recalled(&m).base, PaletteTool::default().base);
        assert!(!crate::regex_tester::Tester::recalled(&m).ignore_case);
    }
}

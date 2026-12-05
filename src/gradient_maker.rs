//! The Gradient maker's state and what it writes, without the window (`gradient_ui` draws it, `gradient_host` puts it
//! in the editor): the stops and what's done to them, the target (the web, or a machine), the three outputs (CSS and
//! the web, a range of palette colours, a colour a line), and the last gradient kept in a side file. The colours
//! come from `gradient`, the web forms from `gradient_css`, the raster code from `raster_lines`.

use crate::colour_picker::{Machine, Snapped};
use crate::gradient::{Dither, Ease, Gradient, Mix, Rgb, Stop};
use crate::gradient_css::{CssOptions, Kind, Scale};
use crate::table_gen::{Base, Form, Size};

/// What the gradient is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Web,
    Machine(Machine),
}

impl Target {
    pub fn key(self) -> String {
        match self {
            Target::Web => "web".into(),
            Target::Machine(m) => format!("{m:?}"),
        }
    }

    pub fn from_key(key: &str) -> Option<Target> {
        if key == "web" { Some(Target::Web) } else { Machine::ALL.into_iter().find(|m| format!("{m:?}") == key).map(Target::Machine) }
    }

    pub fn machine(self) -> Option<Machine> {
        match self {
            Target::Web => None,
            Target::Machine(m) => Some(m),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Web,
    Range,
    Lines,
}

impl Tab {
    pub fn key(self) -> &'static str {
        match self {
            Tab::Web => "web",
            Tab::Range => "range",
            Tab::Lines => "lines",
        }
    }

    pub fn from_key(key: &str) -> Option<Tab> {
        [Tab::Web, Tab::Range, Tab::Lines].into_iter().find(|t| t.key() == key)
    }
}

/// What the first tab writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Css,
    Svg,
    TailwindV3,
    TailwindV4,
    Scale,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::Css, Format::Svg, Format::TailwindV3, Format::TailwindV4, Format::Scale];

    pub fn name(self) -> &'static str {
        match self {
            Format::Css => "CSS gradient",
            Format::Svg => "SVG gradient",
            Format::TailwindV3 => "Tailwind 3 classes",
            Format::TailwindV4 => "Tailwind 4 classes",
            Format::Scale => "Colour scale",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Format::Css => "css",
            Format::Svg => "svg",
            Format::TailwindV3 => "tw3",
            Format::TailwindV4 => "tw4",
            Format::Scale => "scale",
        }
    }
}

/// How an Amiga palette range is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AmigaAs {
    /// The data lines of the form chosen, as for any machine.
    Table,
    /// MOVEs to COLORxx for a copper list (for AGA, in two passes through BPLCON3's LOCT).
    #[default]
    Copper,
    /// A table for graphics.library's LoadRGB32.
    LoadRgb32,
}

impl AmigaAs {
    pub const ALL: [AmigaAs; 3] = [AmigaAs::Table, AmigaAs::Copper, AmigaAs::LoadRgb32];

    pub fn name(self) -> &'static str {
        match self {
            AmigaAs::Table => "Data lines",
            AmigaAs::Copper => "Copper MOVEs to COLORxx",
            AmigaAs::LoadRgb32 => "LoadRGB32 table",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RangeOptions {
    pub count: usize,
    /// The first colour register of the range, by the machine's own number.
    pub first: u16,
    pub form: Form,
    pub base: Base,
    pub per_line: usize,
    pub label: String,
    pub amiga: AmigaAs,
}

impl Default for RangeOptions {
    fn default() -> Self {
        RangeOptions { count: 16, first: 0, form: Form::Motorola, base: Base::Hex, per_line: 8, label: "palette".into(), amiga: AmigaAs::Copper }
    }
}

/// What the Per line tab asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineOptions {
    pub first_line: u16,
    pub last_line: u16,
    pub register: u16,
    pub every: u16,
}

impl Default for LineOptions {
    fn default() -> Self {
        let (first, last) = crate::raster_lines::lines(Machine::Amiga);
        LineOptions { first_line: first, last_line: last, register: 0, every: 1 }
    }
}

/// What the window has been asked to do, for the editor to carry out.
#[derive(Clone, Debug)]
pub enum Asked {
    /// Text at the cursor.
    Insert(String),
    /// A whole program, for a new file.
    Program(String),
    /// A file to save: its text, a name for it and the extension.
    Save(String, String, &'static str),
    /// Colours into Paint's palette from a register on.
    Paint(u8, Vec<Rgb>),
}

/// What the pointer is holding on the stop bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Stop(usize),
    /// The midpoint diamond of the gap after a stop.
    Mid(usize),
}

pub struct Maker {
    pub gradient: Gradient,
    pub drag: Option<Drag>,
    pub target: Target,
    /// Whether the mix has been chosen by hand, so changing the target leaves it.
    mix_touched: bool,
    pub dither: bool,
    dither_touched: bool,
    pub tab: Tab,
    /// The stop being worked on.
    pub selected: Option<usize>,
    pub css: CssOptions,
    pub format: Format,
    pub scale: Scale,
    pub scale_steps: usize,
    pub name: String,
    pub range: RangeOptions,
    pub lines: LineOptions,
    /// What was last written to the side file.
    saved: String,
}

impl Default for Maker {
    fn default() -> Self {
        Maker {
            drag: None,
            gradient: Gradient::new(vec![Stop::new(0.0, [0x1E, 0x3A, 0x8A]), Stop::new(1.0, [0xF9, 0x73, 0x16])], Mix::Oklab),
            target: Target::Web,
            mix_touched: false,
            dither: false,
            dither_touched: false,
            tab: Tab::Web,
            selected: Some(0),
            css: CssOptions::default(),
            format: Format::Css,
            scale: Scale::Variables,
            scale_steps: 9,
            name: "gradient".into(),
            range: RangeOptions::default(),
            lines: LineOptions::default(),
            saved: String::new(),
        }
    }
}

/// The mix a target starts with: OKLab for the web, straight RGB (as the machines' own programs mixed) for a machine.
pub fn default_mix(target: Target) -> Mix {
    if target == Target::Web { Mix::Oklab } else { Mix::Rgb }
}

/// Whether a machine has few enough colours that lines alternating are worth it from the start.
pub fn few_colours(machine: Machine) -> bool {
    let n = crate::colour_picker::palette(machine).len();
    (1..=32).contains(&n)
}

impl Maker {
    /// Changes the target: the mix and the dither go to what the target starts with unless they've been chosen, and the
    /// lines go to the machine's.
    pub fn set_target(&mut self, target: Target) {
        if self.target == target {
            return;
        }
        self.target = target;
        if !self.mix_touched {
            self.gradient.mix = default_mix(target);
        }
        if !self.dither_touched {
            self.dither = target.machine().is_some_and(few_colours);
        }
        if let Some(m) = target.machine() {
            let (first, last) = crate::raster_lines::lines(m);
            if (first, last) != (0, 0) {
                self.lines.first_line = first;
                self.lines.last_line = last;
            }
            self.lines.register = crate::raster_lines::registers(m).first().map_or(0, |r| r.0);
            self.range.first = 0;
        }
    }

    pub fn set_mix(&mut self, mix: Mix) {
        self.gradient.mix = mix;
        self.mix_touched = true;
    }

    pub fn set_dither(&mut self, on: bool) {
        self.dither = on;
        self.dither_touched = true;
    }

    pub fn dither_mode(&self) -> Dither {
        if self.dither { Dither::Lines } else { Dither::None }
    }

    /// `n` colours as the target shows them, dithered if that's on: a colour each line (or column) of the preview.
    pub fn shown(&self, n: usize) -> Vec<Snapped> {
        match self.target {
            Target::Web => self.gradient.sample_rgb(n).into_iter().map(|rgb| Snapped { value: 0, rgb }).collect(),
            Target::Machine(m) => crate::gradient::on_machine(&self.gradient, n, m, self.dither_mode()),
        }
    }

    /// `n` colours the target can show, the nearest (never dithered): for scales, palettes and files.
    pub fn colours(&self, n: usize) -> Vec<Snapped> {
        match self.target {
            Target::Web => self.gradient.sample_rgb(n).into_iter().map(|rgb| Snapped { value: 0, rgb }).collect(),
            Target::Machine(m) => crate::gradient::on_machine(&self.gradient, n, m, Dither::None),
        }
    }

    pub fn colours_rgb(&self, n: usize) -> Vec<Rgb> {
        self.colours(n).into_iter().map(|s| s.rgb).collect()
    }

    // The stops.

    /// A stop at `t`, in the colour the gradient has there. Gives its place.
    pub fn add_stop(&mut self, t: f32) -> usize {
        let t = t.clamp(0.0, 1.0);
        let rgb = crate::gradient::to_rgb(self.gradient.colour_at(t));
        self.add_stop_coloured(t, rgb)
    }

    pub fn add_stop_coloured(&mut self, t: f32, rgb: Rgb) -> usize {
        self.gradient.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        let place = self.gradient.stops.iter().position(|s| s.at > t).unwrap_or(self.gradient.stops.len());
        self.gradient.stops.insert(place, Stop::new(t, rgb));
        self.selected = Some(place);
        place
    }

    /// Where a new stop goes: the middle of the widest gap (counting the ends).
    pub fn widest_gap(&self) -> f32 {
        let stops = self.gradient.sorted();
        let mut best = (stops.first().map_or(1.0, |s| s.at), stops.first().map_or(0.5, |s| s.at / 2.0));
        for pair in stops.windows(2) {
            if pair[1].at - pair[0].at > best.0 {
                best = (pair[1].at - pair[0].at, (pair[0].at + pair[1].at) / 2.0);
            }
        }
        if let Some(last) = stops.last()
            && 1.0 - last.at > best.0
        {
            best = (1.0 - last.at, (1.0 + last.at) / 2.0);
        }
        best.1
    }

    /// Adds a colour in the middle of the widest gap, as the colour picker's Gradient button does.
    pub fn add_colour(&mut self, rgb: Rgb) {
        let at = self.widest_gap();
        self.add_stop_coloured(at, rgb);
    }

    /// Moves a stop to `t`, keeping them in order. Gives its new place.
    pub fn move_stop(&mut self, i: usize, t: f32) -> usize {
        self.gradient.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        let Some(stop) = self.gradient.stops.get_mut(i) else { return i };
        stop.at = t.clamp(0.0, 1.0);
        let moved = *stop;
        // Its gap's settings stay with the stop before the gap, so they're carried with the order: a stop moved past
        // another takes its own along and the others stay where they were.
        let mut stops = std::mem::take(&mut self.gradient.stops);
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        let place = stops.iter().position(|s| *s == moved).unwrap_or(i);
        self.gradient.stops = stops;
        self.selected = Some(place);
        place
    }

    /// Takes a stop away, unless only two are left.
    pub fn remove_stop(&mut self, i: usize) -> bool {
        if self.gradient.stops.len() <= 2 || i >= self.gradient.stops.len() {
            return false;
        }
        self.gradient.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.gradient.stops.remove(i);
        self.selected = Some(i.min(self.gradient.stops.len() - 1));
        true
    }

    /// The gradient the other way round: the colours, the hints and the eases all turned about.
    pub fn reverse(&mut self) {
        let old = self.gradient.sorted();
        let n = old.len();
        self.gradient.stops = (0..n)
            .map(|j| {
                let stop = old[n - 1 - j];
                // The gap after this stop is the old gap before it, turned round.
                let gap = if j + 1 < n { Some(old[n - 2 - j]) } else { None };
                Stop {
                    at: 1.0 - stop.at,
                    rgb: stop.rgb,
                    mid: gap.map_or(0.5, |g| 1.0 - g.mid),
                    ease: gap.map_or(Ease::Linear, |g| match g.ease {
                        Ease::In => Ease::Out,
                        Ease::Out => Ease::In,
                        other => other,
                    }),
                }
            })
            .collect();
        self.selected = self.selected.map(|i| n.saturating_sub(1 + i));
    }

    /// The stops spread evenly from the start to the end, in their order.
    pub fn even_out(&mut self) {
        self.gradient.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        let n = self.gradient.stops.len();
        for (i, stop) in self.gradient.stops.iter_mut().enumerate() {
            stop.at = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
        }
    }

    // What's written.

    /// The first tab's text, for the format chosen.
    pub fn web_text(&self) -> String {
        let g = &self.gradient;
        match self.format {
            Format::Css => crate::gradient_css::css(g, &self.css),
            Format::Svg => crate::gradient_css::svg(g, &self.css, "gradient"),
            Format::TailwindV3 => crate::gradient_css::tailwind(g, &self.css, false),
            Format::TailwindV4 => crate::gradient_css::tailwind(g, &self.css, true),
            Format::Scale => crate::gradient_css::scale(&self.colours_rgb(crate::gradient_css::scale_steps(self.scale, self.scale_steps)), self.scale, &self.name),
        }
    }

    /// GIMP's gradient file.
    pub fn ggr_text(&self) -> String {
        crate::gradient_css::ggr(&self.gradient, &self.name)
    }

    /// GIMP's palette of the scale's colours.
    pub fn gpl_text(&self) -> String {
        crate::gradient_css::gpl(&self.colours_rgb(crate::gradient_css::scale_steps(self.scale, self.scale_steps)), &self.name)
    }

    /// The highest colour register of a machine's range, for the window's limits.
    pub fn most_registers(machine: Machine) -> u16 {
        match machine {
            Machine::Amiga => 31,
            Machine::AmigaAga | Machine::Atari8 => 255,
            Machine::Next => 255,
            Machine::AtariSt | Machine::AtariSte => 15,
            Machine::Spectrum | Machine::C64 | Machine::Msx => 15,
            Machine::Cpc => 15,
            Machine::Bbc => 15,
            Machine::Atari2600 | Machine::Nes => 31,
            // CGRAM's 256 colours, CRAM's 64, the DAC's 256.
            Machine::Snes | Machine::Vga => 255,
            Machine::MegaDrive => 63,
        }
    }

    /// The palette range written for the machine: the data lines in the form chosen, or for the Amiga its copper MOVEs
    /// or LoadRGB32 table. None for the web.
    pub fn range_text(&self) -> Option<String> {
        let machine = self.target.machine()?;
        let r = &self.range;
        let colours = self.colours(r.count.clamp(1, 256));
        Some(match (machine, r.amiga) {
            (Machine::Amiga | Machine::AmigaAga, AmigaAs::Copper) => amiga_copper(&colours, r.first, machine == Machine::AmigaAga),
            (Machine::Amiga | Machine::AmigaAga, AmigaAs::LoadRgb32) => amiga_load_rgb32(&colours, r.first),
            _ => {
                let (size, values) = range_values(machine, &colours);
                let label = if r.label.trim().is_empty() { "palette" } else { r.label.trim() };
                crate::table_gen::write(&values, size, false, r.base, r.per_line.max(1), label, r.form)
            }
        })
    }

    /// What to know about the range: which registers it fills, and how the machine takes the numbers.
    pub fn range_notes(&self) -> Vec<String> {
        use crate::i18n::tf;
        let Some(machine) = self.target.machine() else { return Vec::new() };
        let (first, count) = (self.range.first, self.range.count.clamp(1, 256) as u16);
        let last = first + count - 1;
        let mut notes = vec![tf!("{count} colours for registers {first} to {last}.")];
        match machine {
            Machine::Amiga | Machine::AmigaAga => {
                let address = 0xDFF180 + 2 * u32::from(first % 32);
                notes.push(tf!("COLOR{:02} is at ${address:06X}; each colour is the word $0RGB.", first % 32));
                if first as usize + count as usize > 32 && machine == Machine::Amiga {
                    notes.push(crate::i18n::tr("The Amiga's original and enhanced chips have 32 colour registers: the rest are left out of the copper list.").to_string());
                }
            }
            Machine::AtariSt | Machine::AtariSte => notes.push(tf!("The palette starts at $FF8240: each register is a word, $0RGB, two bytes on from the one before.")),
            Machine::Next => notes.push(crate::i18n::tr("NextReg $40 picks the palette entry, then NextReg $44 takes two bytes for each colour: RRRGGGBB, then the lowest blue bit.").to_string()),
            Machine::Cpc => notes.push(crate::i18n::tr("The numbers are the firmware's (the BASIC INK numbers), 0 to 26.").to_string()),
            _ => {}
        }
        notes
    }

    /// The raster gradient for the machine that has them (see `raster_lines::machines`), with the colours a line.
    pub fn lines_written(&self) -> Option<crate::raster_lines::Written> {
        let machine = self.target.machine().filter(|m| crate::raster_lines::machines().contains(m))?;
        let colours = self.line_colours()?;
        let o = &self.lines;
        crate::raster_lines::write(machine, &colours, &crate::raster_lines::Options { first_line: o.first_line, register: o.register, every: o.every.max(1) })
    }

    /// How many colours the lines have: one for every `every` lines from the first to the last.
    pub fn line_count(&self) -> usize {
        let o = &self.lines;
        (usize::from(o.last_line.saturating_sub(o.first_line)) / usize::from(o.every.max(1)) + 1).min(2048)
    }

    /// The colour of each of the lines (every `every` of them), dithered if that's on.
    pub fn line_colours(&self) -> Option<Vec<Snapped>> {
        let machine = self.target.machine()?;
        Some(crate::gradient::on_machine(&self.gradient, self.line_count(), machine, self.dither_mode()))
    }

    // Keeping the last gradient.

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for s in self.gradient.sorted() {
            out.push_str(&format!("stop={},{:02x}{:02x}{:02x},{},{}\n", s.at, s.rgb[0], s.rgb[1], s.rgb[2], s.mid, s.ease.key()));
        }
        let c = &self.css;
        out.push_str(&format!("mix={}\ntarget={}\nmix_touched={}\ndither={}\ndither_touched={}\ntab={}\n", self.gradient.mix.key(), self.target.key(), u8::from(self.mix_touched), u8::from(self.dither), u8::from(self.dither_touched), self.tab.key()));
        out.push_str(&format!("kind={}\nangle={}\nside={}\nrepeating={}\nrepeat={}\ncircle={}\nsize={}\nat={},{}\nfrom={}\nfallback={}\neased={}\nsteps={}\nhard={}\n", c.kind.key(), c.angle, c.side.map_or(-1, |s| s as i32), u8::from(c.repeating), c.repeat, u8::from(c.circle), c.size, c.at[0], c.at[1], c.from, u8::from(c.fallback), u8::from(c.eased), c.steps, u8::from(c.hard)));
        out.push_str(&format!("format={}\nscale={}\nscale_steps={}\nname={}\n", self.format.key(), self.scale.key(), self.scale_steps, self.name.replace('\n', " ")));
        out
    }

    /// The gradient as `to_text` kept it; what isn't understood is left as it is.
    pub fn from_text(text: &str) -> Maker {
        let mut m = Maker::default();
        let mut stops = Vec::new();
        let flag = |v: &str| v == "1";
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key {
                "stop" => {
                    let p: Vec<&str> = value.split(',').collect();
                    if let [at, colour, mid, ease] = p[..]
                        && let (Ok(at), Some((rgb, _)), Ok(mid), Some(ease)) = (at.parse::<f32>(), crate::colour_picker::parse_web(&format!("#{colour}")), mid.parse::<f32>(), Ease::from_key(ease))
                    {
                        stops.push(Stop { at: at.clamp(0.0, 1.0), rgb, mid: mid.clamp(0.01, 0.99), ease });
                    }
                }
                "mix" => m.gradient.mix = Mix::from_key(value).unwrap_or(m.gradient.mix),
                "target" => m.target = Target::from_key(value).unwrap_or(Target::Web),
                "mix_touched" => m.mix_touched = flag(value),
                "dither" => m.dither = flag(value),
                "dither_touched" => m.dither_touched = flag(value),
                "tab" => m.tab = Tab::from_key(value).unwrap_or_default(),
                "kind" => m.css.kind = Kind::ALL.into_iter().find(|k| k.key() == value).unwrap_or_default(),
                "angle" => m.css.angle = value.parse().unwrap_or(90.0),
                "side" => m.css.side = value.parse::<usize>().ok().filter(|s| *s < crate::gradient_css::SIDES.len()),
                "repeating" => m.css.repeating = flag(value),
                "repeat" => m.css.repeat = value.parse::<f32>().unwrap_or(25.0).clamp(1.0, 1000.0),
                "circle" => m.css.circle = flag(value),
                "size" => m.css.size = value.parse::<usize>().unwrap_or(0).min(crate::gradient_css::SIZES.len() - 1),
                "at" => {
                    if let Some((x, y)) = value.split_once(',')
                        && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
                    {
                        m.css.at = [x, y];
                    }
                }
                "from" => m.css.from = value.parse().unwrap_or(0.0),
                "fallback" => m.css.fallback = flag(value),
                "eased" => m.css.eased = flag(value),
                "steps" => m.css.steps = value.parse::<usize>().unwrap_or(8).clamp(2, 64),
                "hard" => m.css.hard = flag(value),
                "format" => m.format = Format::ALL.into_iter().find(|f| f.key() == value).unwrap_or_default(),
                "scale" => m.scale = Scale::from_key(value).unwrap_or_default(),
                "scale_steps" => m.scale_steps = value.parse::<usize>().unwrap_or(9).clamp(1, 256),
                "name" => m.name = value.to_string(),
                _ => {}
            }
        }
        if stops.len() >= 2 {
            m.gradient.stops = stops;
        }
        // The lines and the register go with the machine.
        let target = m.target;
        m.target = Target::Web;
        let (mix, touched, dither, dither_touched) = (m.gradient.mix, m.mix_touched, m.dither, m.dither_touched);
        m.set_target(target);
        (m.gradient.mix, m.mix_touched, m.dither, m.dither_touched) = (mix, touched, dither, dither_touched);
        m.saved = m.to_text();
        m.selected = Some(0);
        m
    }

    /// Where the last gradient is kept: beside the settings, so an older Limoniter's rewriting of them leaves it.
    fn side_file() -> Option<std::path::PathBuf> {
        if cfg!(test) {
            return None;
        }
        crate::app::settings_folder().map(|dir| dir.join("gradient-maker.txt"))
    }

    pub fn load() -> Maker {
        Self::side_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Maker::from_text(&t)).unwrap_or_default()
    }

    /// Writes the gradient to its file if it's changed since.
    pub fn save_if_changed(&mut self) {
        let text = self.to_text();
        if text != self.saved {
            if let Some(path) = Self::side_file() {
                let _ = std::fs::write(path, &text);
            }
            self.saved = text;
        }
    }
}

/// The numbers of a range as a table: their size and values. The Next's nine bits go as two bytes each.
fn range_values(machine: Machine, colours: &[Snapped]) -> (Size, Vec<i64>) {
    match machine {
        Machine::Amiga | Machine::AtariSt | Machine::AtariSte => (Size::Word, colours.iter().map(|c| i64::from(c.value)).collect()),
        Machine::Snes | Machine::MegaDrive => (Size::Word, colours.iter().map(|c| i64::from(c.value)).collect()),
        // The DAC takes red, green and blue as three bytes of 0 to 63, as they're written to $3C9.
        Machine::Vga => (Size::Byte, colours.iter().flat_map(|c| [c.value >> 12 & 63, c.value >> 6 & 63, c.value & 63].map(i64::from)).collect()),
        Machine::AmigaAga => (Size::Long, colours.iter().map(|c| i64::from(c.value)).collect()),
        Machine::Next => (Size::Byte, colours.iter().flat_map(|c| [i64::from(c.value >> 1), i64::from(c.value & 1)]).collect()),
        _ => (Size::Byte, colours.iter().map(|c| i64::from(c.value)).collect()),
    }
}

/// MOVEs to COLORxx for a copper list. AGA writes each bank's high nibbles, then its low nibbles with LOCT on.
fn amiga_copper(colours: &[Snapped], first: u16, aga: bool) -> String {
    use crate::amiga_hw::{Copper, copper_line};
    let mut out = Vec::new();
    let mov = |register: u16, value: u16| copper_line(Copper::Move { register, value });
    if !aga {
        for (i, c) in colours.iter().enumerate() {
            let n = first + i as u16;
            if n < 32 {
                out.push(mov(0x180 + 2 * n, c.value as u16));
            }
        }
        return out.join("\n");
    }
    let mut banks: Vec<u16> = (0..colours.len() as u16).map(|i| (first + i) / 32).collect();
    banks.dedup();
    for bank in banks {
        for low in [false, true] {
            out.push(mov(0x106, 0x0C00 | bank << 13 | if low { 0x200 } else { 0 }));
            for (i, c) in colours.iter().enumerate() {
                let n = first + i as u16;
                if n / 32 == bank {
                    let [r, g, b] = c.rgb.map(u16::from);
                    let value = if low { (r & 15) << 8 | (g & 15) << 4 | (b & 15) } else { (r >> 4) << 8 | (g >> 4) << 4 | (b >> 4) };
                    out.push(mov(0x180 + 2 * (n % 32), value));
                }
            }
        }
    }
    out.push(mov(0x106, 0x0C00));
    out.join("\n")
}

/// The table graphics.library's LoadRGB32 takes: a count and the first register, then a long each for red, green and
/// blue (the 8 bits repeated to fill 32), and a zero.
fn amiga_load_rgb32(colours: &[Snapped], first: u16) -> String {
    let mut out = format!("colours:\n\tdc.w\t{},{first}\n", colours.len());
    for c in colours {
        let [r, g, b] = c.rgb.map(|v| u32::from(v) * 0x0101_0101);
        out.push_str(&format!("\tdc.l\t${r:08X},${g:08X},${b:08X}\n"));
    }
    out.push_str("\tdc.l\t0\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maker() -> Maker {
        let mut m = Maker::default();
        m.gradient.stops = vec![Stop::new(0.0, [0, 0, 0]), Stop::new(1.0, [255, 255, 255])];
        m
    }

    #[test]
    fn the_snes_mega_drive_and_vga_take_their_own_shapes_of_number() {
        let white = [crate::colour_picker::snap(Machine::Vga, [255, 255, 255])];
        assert_eq!(range_values(Machine::Vga, &white), (Size::Byte, vec![63, 63, 63]), "the DAC's three bytes");
        let white = [crate::colour_picker::snap(Machine::Snes, [255, 255, 255])];
        assert_eq!(range_values(Machine::Snes, &white), (Size::Word, vec![0x7FFF]));
        assert_eq!(Maker::most_registers(Machine::MegaDrive), 63);
    }

    #[test]
    fn stops_are_added_moved_and_removed_in_order() {
        let mut m = maker();
        let i = m.add_stop(0.5);
        assert_eq!(i, 1);
        assert_eq!(m.gradient.stops[1].rgb, [99, 99, 99], "the colour already there, in OKLab");
        let i = m.move_stop(1, 1.0);
        assert!(i >= 1);
        let i = m.move_stop(i, 0.25);
        assert_eq!((i, m.selected), (1, Some(1)));
        assert_eq!(m.gradient.stops.iter().map(|s| s.at).collect::<Vec<_>>(), [0.0, 0.25, 1.0]);
        assert!(m.remove_stop(1));
        assert!(!m.remove_stop(0), "two are the fewest");
    }

    #[test]
    fn reverse_turns_the_hints_and_eases_about_and_even_out_spaces_them() {
        let mut m = maker();
        m.gradient.stops[0].mid = 0.25;
        m.gradient.stops[0].ease = Ease::In;
        m.add_stop_coloured(0.2, [255, 0, 0]);
        let before = m.gradient.sorted();
        m.reverse();
        let after = m.gradient.sorted();
        assert_eq!(after[0].rgb, [255, 255, 255]);
        // The gap from red to white (the second) is now the first gap, turned round; the first gap's is now the last's.
        assert_eq!(after[1].rgb, [255, 0, 0]);
        assert_eq!((after[1].mid, after[1].ease), (0.75, Ease::Out));
        assert_eq!(after[0].mid, 0.5);
        assert!((after[1].at - 0.8).abs() < 1e-6);
        m.reverse();
        let back = m.gradient.sorted();
        assert!(back.iter().zip(&before).all(|(a, b)| (a.at - b.at).abs() < 1e-6 && (a.mid, a.ease, a.rgb) == (b.mid, b.ease, b.rgb)), "{back:?}");
        m.even_out();
        assert_eq!(m.gradient.stops.iter().map(|s| s.at).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
    }

    #[test]
    fn the_target_sets_the_mix_and_the_dither_until_they_are_chosen() {
        let mut m = Maker::default();
        assert_eq!(m.gradient.mix, Mix::Oklab);
        m.set_target(Target::Machine(Machine::C64));
        assert_eq!((m.gradient.mix, m.dither), (Mix::Rgb, true));
        m.set_target(Target::Machine(Machine::Amiga));
        assert!(!m.dither, "the Amiga has 4096 colours");
        assert_eq!((m.lines.first_line, m.lines.last_line), (0x2C, 0x12B));
        m.set_mix(Mix::Oklab);
        m.set_target(Target::Web);
        assert_eq!(m.gradient.mix, Mix::Oklab);
        m.set_target(Target::Machine(Machine::C64));
        assert_eq!(m.gradient.mix, Mix::Oklab, "chosen by hand, so kept");
    }

    #[test]
    fn a_colour_goes_in_the_widest_gap() {
        let mut m = maker();
        m.add_stop_coloured(0.9, [9, 9, 9]);
        m.add_colour([255, 0, 0]);
        assert_eq!(m.gradient.stops.iter().map(|s| s.rgb).collect::<Vec<_>>(), [[0, 0, 0], [255, 0, 0], [9, 9, 9], [255, 255, 255]]);
        assert!((m.gradient.stops[1].at - 0.45).abs() < 1e-6);
    }

    #[test]
    fn the_gradient_is_kept_as_text_and_comes_back() {
        let mut m = Maker::default();
        m.set_target(Target::Machine(Machine::C64));
        m.gradient.stops[0].mid = 0.3;
        m.gradient.stops[0].ease = Ease::Smooth;
        m.css.angle = 45.0;
        m.css.kind = Kind::Conic;
        m.name = "sunset".into();
        let text = m.to_text();
        let back = Maker::from_text(&text);
        assert_eq!(back.gradient, m.gradient);
        assert_eq!((back.target, back.dither, back.css.angle, back.css.kind, back.name.as_str()), (m.target, true, 45.0, Kind::Conic, "sunset"));
        assert_eq!(back.to_text(), text);
        // Rubbish is left out, not trusted.
        let junk = Maker::from_text("stop=x\nmix=none\ntarget=pdp11\nangle=left\nsteps=900000");
        assert_eq!(junk.gradient, Maker::default().gradient);
        assert_eq!((junk.target, junk.css.steps), (Target::Web, 64));
    }

    #[test]
    fn a_palette_range_is_written_for_the_machine() {
        let mut m = maker();
        m.set_target(Target::Machine(Machine::C64));
        m.range.count = 4;
        m.range.per_line = 4;
        let text = m.range_text().unwrap();
        assert!(text.starts_with("palette:\n        dc.b"), "{text}");
        m.range.form = Form::Acme;
        assert!(m.range_text().unwrap().contains("!byte"));
        m.set_target(Target::Web);
        assert_eq!(m.range_text(), None);
        // The Amiga's copper list, from COLOR02, and the LoadRGB32 table.
        m.set_target(Target::Machine(Machine::Amiga));
        m.range.first = 2;
        m.range.count = 2;
        assert_eq!(m.range_text().unwrap(), "dc.w $0184,$0000\t; COLOR02\ndc.w $0186,$0FFF\t; COLOR03");
        m.range.amiga = AmigaAs::LoadRgb32;
        assert_eq!(m.range_text().unwrap(), "colours:\n\tdc.w\t2,2\n\tdc.l\t$00000000,$00000000,$00000000\n\tdc.l\t$FFFFFFFF,$FFFFFFFF,$FFFFFFFF\n\tdc.l\t0\n");
        m.range.amiga = AmigaAs::Table;
        m.range.form = Form::Motorola;
        let table = m.range_text().unwrap();
        assert!(table.contains("dc.w") && table.contains("$0000,$0FFF"), "{table}");
        // AGA goes through BPLCON3's LOCT: the high nibbles, then the low ones.
        m.set_target(Target::Machine(Machine::AmigaAga));
        m.range.amiga = AmigaAs::Copper;
        let aga = m.range_text().unwrap();
        assert_eq!(aga.lines().count(), 2 * (1 + 2) + 1);
        assert!(aga.lines().next().unwrap().starts_with("dc.w $0106,$0C00") && aga.contains("$0E00"), "{aga}");
    }

    #[test]
    fn the_next_takes_two_bytes_a_colour() {
        let mut m = maker();
        m.set_target(Target::Machine(Machine::Next));
        m.range.count = 2;
        m.range.per_line = 8;
        assert!(m.range_text().unwrap().contains("$00,$00,$FF,$01"), "{}", m.range_text().unwrap());
    }

    #[test]
    fn a_line_gradient_is_a_copper_list_for_the_amiga_and_nothing_for_the_web() {
        let mut m = maker();
        assert!(m.lines_written().is_none());
        m.set_target(Target::Machine(Machine::Amiga));
        m.lines.last_line = 0x2C + 3;
        assert_eq!(m.line_count(), 4);
        let written = m.lines_written().unwrap();
        assert_eq!(written.source.lines().count(), 8, "a WAIT and a MOVE on each of four lines: {}", written.source);
        m.lines.every = 2;
        assert_eq!(m.line_count(), 2);
        // A machine not in raster_lines::machines() has no per-line source.
        m.set_target(Target::Machine(Machine::Spectrum));
        assert!(crate::raster_lines::machines().contains(&Machine::Amiga));
        assert_eq!(m.lines_written().is_some(), crate::raster_lines::machines().contains(&Machine::Spectrum));
    }

    #[test]
    fn what_the_target_shows_is_snapped_and_dithered() {
        let mut m = maker();
        m.set_target(Target::Machine(Machine::C64));
        let flat: Vec<Rgb> = m.shown(32).iter().map(|s| s.rgb).collect();
        let palette = crate::colour_picker::palette(Machine::C64);
        assert!(flat.iter().all(|c| palette.contains(c)));
        m.set_dither(false);
        let plain: Vec<Rgb> = m.shown(32).iter().map(|s| s.rgb).collect();
        assert!(plain.windows(2).filter(|w| w[0] != w[1]).count() <= 6, "bands: {plain:?}");
        assert!(flat.windows(2).filter(|w| w[0] != w[1]).count() > plain.windows(2).filter(|w| w[0] != w[1]).count(), "dithering changes colour more often");
    }
}

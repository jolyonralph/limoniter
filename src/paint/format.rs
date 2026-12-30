//! The machines' formats as data: what size a picture is, the shape of its pixel, its palette (fixed, or chosen from
//! a depth or a pool) and the limits the machine puts on it. For the machines that keep colours in cells (the
//! Spectrum's INK and PAPER per 8x8, the C64's two or three per cell, the MSX's per 8x1) there are the cell rules
//! and what to do when a stroke breaks them.

use super::page::Rect;
use super::palette::{Palette, Rgb, starting_colours};

/// What a picture's pixels are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An index into the palette.
    Indexed,
    /// Amiga Extra Halfbrite: indexes into 32 colours and their halves.
    HalfBright,
    /// Amiga HAM6 and HAM8: colours, shown as the Amiga's hold-and-modify makes them (a later step).
    Ham6,
    Ham8,
    /// AAA's: ten planes, so that a pixel changes all eight bits of a gun.
    Ham10,
    TrueColour,
}

impl Kind {
    /// Whether the pixels are palette indexes (the others keep colours).
    pub fn uses_palette(self) -> bool {
        matches!(self, Kind::Indexed | Kind::HalfBright)
    }
}

/// What happens when a stroke asks for more colours in a cell than the machine allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clash {
    /// The stroke wins: the cell's less used colour gives way to the new one, and its pixels are repainted.
    #[default]
    Recolour,
    /// The cell's colours are left; a pixel is painted only if its colour is one of them (or there's room).
    Lock,
    /// A colour the cell can't have is painted as the nearest of those it can.
    Nearest,
}

impl Clash {
    pub const ALL: [Clash; 3] = [Clash::Recolour, Clash::Lock, Clash::Nearest];

    /// The word the settings keep it as.
    pub fn code(self) -> &'static str {
        match self {
            Clash::Recolour => "recolour",
            Clash::Lock => "lock",
            Clash::Nearest => "nearest",
        }
    }

    pub fn from_code(code: &str) -> Clash {
        Clash::ALL.into_iter().find(|c| c.code() == code).unwrap_or_default()
    }

    /// What the Mode menu calls it.
    pub fn name(self) -> &'static str {
        match self {
            Clash::Recolour => "Recolour the cell",
            Clash::Lock => "Keep the cell's colours",
            Clash::Nearest => "Use the nearest of the cell's colours",
        }
    }
}

/// A limit on the colours in each cell of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRule {
    pub width: usize,
    pub height: usize,
    /// How many colours a cell may have (not counting the background, if there is one).
    pub max: usize,
    /// The colours of the Spectrum's kind: the palette's first eight and then the same eight bright, a cell's
    /// colours must all be bright or all not (black is both).
    pub shared_bright: bool,
    /// Every cell may also have the picture's background colour (the C64's multicolour). With banks, the first entry
    /// of every bank is its see-through place, which shows this background (the backdrop).
    pub background: bool,
    /// Palette banks, as (how many palettes, colours in each): a cell takes all its colours from one of them (the
    /// Mega Drive's 4 palettes of 16, the NES's 4 of 4). See `banks`.
    pub banks: Option<(usize, usize)>,
}

impl CellRule {
    /// Whether a cell's colours are kept as bits the way the 8-bit machines keep them (two colours, or three and the
    /// background): then a cell has an INK and a PAPER, a bitmap to show, and can be inverted. A tile of up to 15
    /// colours from a palette (the later arcade boards') is only held to its number of colours.
    pub fn keeps_bits(&self) -> bool {
        self.max <= 3 && self.banks.is_none()
    }
}

/// How many cells there are.
pub fn cell_count(rule: &CellRule, width: usize, height: usize) -> usize {
    width.div_ceil(rule.width) * height.div_ceil(rule.height)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    /// Never changes: what a setting or a file can call it by.
    pub id: &'static str,
    /// The machine, as the New picture box lists it.
    pub group: &'static str,
    pub name: &'static str,
    pub width: usize,
    pub height: usize,
    /// A pixel's width for its height.
    pub aspect: f32,
    pub kind: Kind,
    /// Bits a machine keeps for each of red, green and blue.
    pub depth: u8,
    /// The palette to start with.
    pub palette: Vec<Rgb>,
    /// Whether the machine fixes its colours (the Spectrum's and C64's), so they can't be changed.
    pub fixed: bool,
    /// The places of a fixed palette that can still be chosen (CGA's background).
    pub free: Vec<u8>,
    /// The colours that can be chosen from, if the machine has a list.
    pub pool: Vec<Rgb>,
    /// The index that is clear, for sprites.
    pub transparent: Option<u8>,
    pub cells: Option<CellRule>,
    pub clash: Clash,
    /// Whether the hardware fixes the size (a Spectrum screen); false for sheets and maps.
    pub size_fixed: bool,
    /// How many bitplanes the machine keeps the picture in (0 where it isn't kept in planes).
    pub planes: u8,
    /// The most bitplanes this mode allows, where the picture's depth can be chosen (the Amiga's plain modes);
    /// 0 where the depth is fixed.
    pub max_planes: u8,
    /// A size is a multiple of this (the Amiga's pictures are made of 16-pixel words).
    pub step: usize,
    /// The largest width and height a picture of this machine may have.
    pub max_size: (usize, usize),
    /// Whether a new picture's first layer is clear (see-through) rather than solid: icons start that way.
    pub starts_clear: bool,
    /// A 640x200 one-bit picture that is shown as an NTSC composite monitor shows it (CGA artifact colours).
    pub composite: bool,
}

/// How wide a pixel is for its height when a picture of this size fills a 4:3 screen.
pub(super) fn four_three(w: usize, h: usize) -> f32 {
    4.0 * h as f32 / (3.0 * w as f32)
}

pub(super) fn base(id: &'static str, group: &'static str, name: &'static str, width: usize, height: usize, colours: usize, depth: u8) -> Format {
    Format {
        id,
        group,
        name,
        width,
        height,
        aspect: 1.0,
        kind: Kind::Indexed,
        depth,
        palette: starting_colours(colours),
        fixed: false,
        free: Vec::new(),
        pool: Vec::new(),
        transparent: None,
        cells: None,
        clash: Clash::Recolour,
        size_fixed: true,
        planes: 0,
        max_planes: 0,
        step: 1,
        max_size: (4096, 4096),
        starts_clear: false,
        composite: false,
    }
}

impl Format {
    /// A picture of any size and number of colours (2 to 256), for no machine in particular.
    pub fn custom(width: usize, height: usize, colours: usize) -> Format {
        let mut f = base("custom", "Custom", "Custom", width.max(1), height.max(1), colours.clamp(2, 256), 8);
        f.size_fixed = false;
        f
    }

    pub fn colours(&self) -> usize {
        self.palette.len() * if self.kind == Kind::HalfBright { 2 } else { 1 }
    }

    /// Two colours or fewer, in a palette mode: no monochrome machines are offered.
    pub fn is_monochrome(&self) -> bool {
        self.kind.uses_palette() && self.colours() <= 2
    }

    /// The same format at another size, where the hardware lets it.
    pub fn with_size(&self, width: usize, height: usize) -> Format {
        if self.size_fixed {
            return self.clone();
        }
        let fit = |v: usize, most: usize| {
            let step = self.step.max(1);
            (v.max(1).div_ceil(step) * step).min(most / step * step).max(step)
        };
        Format { width: fit(width, self.max_size.0), height: fit(height, self.max_size.1), ..self.clone() }
    }

    /// Whether the picture's depth (its bitplanes) can be chosen.
    pub fn depth_choosable(&self) -> bool {
        self.max_planes > 0 && self.kind == Kind::Indexed
    }

    /// The same format with this many bitplanes, so 2 to the power of them colours, as far as the mode allows.
    pub fn with_planes(&self, planes: u8) -> Format {
        if !self.depth_choosable() {
            return self.clone();
        }
        let planes = planes.clamp(1, self.max_planes);
        Format { planes, palette: starting_colours(1 << planes), ..self.clone() }
    }

    /// The palette a new picture starts with.
    pub fn new_palette(&self) -> Palette {
        let mut p = if self.kind == Kind::HalfBright {
            Palette::extra_halfbrite(self.palette.clone(), self.depth)
        } else if self.fixed {
            let mut p = Palette::fixed(self.palette.clone());
            p.depth = self.depth;
            for &i in &self.free {
                if let Some(l) = p.locked.get_mut(usize::from(i)) {
                    *l = false;
                }
            }
            p
        } else {
            Palette::new(self.palette.clone(), self.depth)
        };
        p.pool = self.pool.clone();
        if !p.pool.is_empty() && !self.fixed {
            let snapped: Vec<Rgb> = p.colours.iter().map(|&c| p.snapped(c)).collect();
            p.colours = snapped;
        }
        p.transparent = self.transparent;
        p
    }

    /// Every format Paint offers, machine by machine, in the order the New picture box lists them.
    pub fn presets() -> Vec<Format> {
        let mut all = Vec::new();
        all.extend(amiga());
        all.extend(amiga_icons());
        all.extend(pc());
        all.extend(arcade());
        all.extend(super::consoles::nintendo());
        all.extend(super::consoles::sega());
        all.extend(c64());
        all.extend(spectrum());
        all.extend(next());
        all.extend(atari_st());
        all.extend(cpc());
        all.extend(msx_bbc_atari8());
        all.extend(modern());
        all
    }

    /// The machines' names in order, each once.
    pub fn groups() -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for f in Format::presets() {
            if !out.contains(&f.group) {
                out.push(f.group);
            }
        }
        out
    }
}

pub fn preset(id: &str) -> Option<Format> {
    Format::presets().into_iter().find(|f| f.id == id)
}

/// Pictures for today's screens: true colour with an alpha channel, square pixels, and any size. They are made for
/// icons and favicons, which Export icon set turns into the files a web site or an app wants.
fn modern() -> Vec<Format> {
    let make = |id, name, size: usize| {
        let mut f = base(id, "Modern", name, size, size, 32, 8);
        f.kind = Kind::TrueColour;
        f.size_fixed = false;
        f.starts_clear = true;
        f
    };
    vec![
        make("modern-icon-512", "App icon / favicon 512x512, true colour with transparency", 512),
        make("modern-favicon-32", "Favicon 32x32", 32),
        make("modern-icon-16", "Icon 16x16", 16),
        make("modern-apple-touch-180", "Apple touch icon 180x180", 180),
        make("modern-pwa-192", "PWA icon 192x192", 192),
    ]
}

/// The kinds of Workbench icon (`.info`) as pictures. Any size up to what the kind can hold; a classic icon is on
/// Workbench's own colours, which can't be changed, and the others bring their own palettes (a GlowIcon's pictures
/// share up to 256, a NewIcon's up to 255 and one see-through) or are true colour (OS 4's PNG icons).
fn amiga_icons() -> Vec<Format> {
    use crate::amiga_icon::{Make, classic_palette};
    let group = "Amiga icons";
    let mut v = Vec::new();
    let mut add = |id: &'static str, name: &'static str, colours: usize, depth: u8, most: usize, kind: Kind, fixed: Option<Make>| {
        let mut f = base(id, group, name, 32, 32, colours, depth);
        f.kind = kind;
        f.size_fixed = false;
        f.starts_clear = true;
        f.max_size = (most, most);
        if let Some(make) = fixed {
            f.palette = classic_palette(make).to_vec();
            f.fixed = true;
        }
        v.push(f);
    };
    add("amiga-icon-classic-wb1", "Classic icon, 4 colours (Workbench 1.3)", 4, 4, 1024, Kind::Indexed, Some(Make::Classic4Old));
    add("amiga-icon-classic-4", "Classic icon, 4 colours (Workbench 2 and later)", 4, 4, 1024, Kind::Indexed, Some(Make::Classic4));
    add("amiga-icon-classic-8", "Classic icon, 8 colours (Workbench 2 and later)", 8, 4, 1024, Kind::Indexed, Some(Make::Classic8));
    add("amiga-icon-newicons", "NewIcons, up to 255 colours and see-through", 255, 8, 93, Kind::Indexed, None);
    add("amiga-icon-glow", "GlowIcons (OS 3.5), up to 256 colours", 256, 8, 256, Kind::Indexed, None);
    add("amiga-icon-png", "PNG icon (OS 4), true colour", 32, 8, 1024, Kind::TrueColour, None);
    v
}

/// The Amiga's chip sets as machines of their own: what each can show, and so how deep a picture may be.
fn amiga() -> Vec<Format> {
    use crate::amiga_planar::Resolution::{Hires, Lores, SuperHires};
    let mut v = Vec::new();
    // `planes` is the most bitplanes a mode has; a mode of fixed depth (HAM, Extra Halfbrite) gives 0 for `choose`.
    let mut add = |group: &'static str, id: &'static str, name: &'static str, (w, h): (usize, usize), planes: u8, kind: Kind, aspect: f32, choose: bool| {
        let old = group == "Amiga OCS/ECS";
        let colours = match kind {
            Kind::HalfBright => 32,
            Kind::Ham6 => 16,
            Kind::Ham8 => 64,
            Kind::Ham10 => 256,
            Kind::TrueColour => 32,
            _ => 1 << planes,
        };
        let mut f = base(id, group, name, w, h, colours, if old { 4 } else { 8 });
        f.kind = kind;
        f.aspect = aspect;
        f.planes = planes;
        f.max_planes = if choose { planes } else { 0 };
        f.size_fixed = false;
        f.step = 16;
        f.max_size = (2048, if old { 576 } else { 1024 });
        v.push(f);
    };
    let (o, e) = ("Amiga OCS/ECS", "Amiga AGA");
    let (lo, hi, sh) = (Lores.aspect(false), Hires.aspect(false), SuperHires.aspect(false));
    let (lo_i, hi_i, sh_i) = (Lores.aspect(true), Hires.aspect(true), SuperHires.aspect(true));
    add(o, "amiga-lores-pal", "Lo-Res 320x256, 32 colours (PAL)", (320, 256), 5, Kind::Indexed, lo, true);
    add(o, "amiga-lores-ntsc", "Lo-Res 320x200, 32 colours (NTSC)", (320, 200), 5, Kind::Indexed, lo, true);
    add(o, "amiga-lores-interlace", "Lo-Res interlace 320x512, 32 colours", (320, 512), 5, Kind::Indexed, lo_i, true);
    add(o, "amiga-ehb", "Extra Halfbrite 320x256, 64 colours", (320, 256), 6, Kind::HalfBright, lo, false);
    add(o, "amiga-ham6", "HAM6 320x256, 4096 colours", (320, 256), 6, Kind::Ham6, lo, false);
    add(o, "amiga-ham6-interlace", "HAM6 interlace 320x512, 4096 colours", (320, 512), 6, Kind::Ham6, lo_i, false);
    add(o, "amiga-hires", "Hi-Res 640x256, 16 colours", (640, 256), 4, Kind::Indexed, hi, true);
    add(o, "amiga-hires-interlace", "Hi-Res interlace 640x512, 16 colours", (640, 512), 4, Kind::Indexed, hi_i, true);
    add(o, "amiga-ecs-superhires", "ECS Super-Hires 1280x256, 4 colours", (1280, 256), 2, Kind::Indexed, sh, true);
    add(o, "amiga-ecs-productivity", "ECS Productivity 640x480, 4 colours", (640, 480), 2, Kind::Indexed, 1.0, true);
    add(e, "amiga-aga-lores", "AGA Lo-Res 320x256, 256 colours (PAL)", (320, 256), 8, Kind::Indexed, lo, true);
    add(e, "amiga-aga-lores-ntsc", "AGA Lo-Res 320x200, 256 colours (NTSC)", (320, 200), 8, Kind::Indexed, lo, true);
    add(e, "amiga-aga-lores-interlace", "AGA Lo-Res interlace 320x512, 256 colours", (320, 512), 8, Kind::Indexed, lo_i, true);
    add(e, "amiga-aga-hires", "AGA Hi-Res 640x256, 256 colours (PAL)", (640, 256), 8, Kind::Indexed, hi, true);
    add(e, "amiga-aga-hires-ntsc", "AGA Hi-Res 640x200, 256 colours (NTSC)", (640, 200), 8, Kind::Indexed, hi, true);
    add(e, "amiga-aga-interlace", "AGA Hi-Res interlace 640x512, 256 colours", (640, 512), 8, Kind::Indexed, hi_i, true);
    add(e, "amiga-aga-superhires", "AGA Super-Hires 1280x256, 256 colours (PAL)", (1280, 256), 8, Kind::Indexed, sh, true);
    add(e, "amiga-aga-superhires-ntsc", "AGA Super-Hires 1280x200, 256 colours (NTSC)", (1280, 200), 8, Kind::Indexed, sh, true);
    add(e, "amiga-aga-superhires-interlace", "AGA Super-Hires interlace 1280x512, 256 colours", (1280, 512), 8, Kind::Indexed, sh_i, true);
    add(e, "amiga-aga-ehb", "AGA Extra Halfbrite 320x256, 64 colours", (320, 256), 6, Kind::HalfBright, lo, false);
    // AGA can hold and modify at every resolution: HAM6 with 24-bit base colours, and HAM8.
    add(e, "amiga-aga-ham6", "AGA HAM6 320x256, 4096 colours", (320, 256), 6, Kind::Ham6, lo, false);
    add(e, "amiga-aga-ham6-hires", "AGA HAM6 Hi-Res 640x256, 4096 colours", (640, 256), 6, Kind::Ham6, hi, false);
    add(e, "amiga-aga-ham6-interlace", "AGA HAM6 Hi-Res interlace 640x512, 4096 colours", (640, 512), 6, Kind::Ham6, hi_i, false);
    add(e, "amiga-aga-ham6-superhires", "AGA HAM6 Super-Hires 1280x256, 4096 colours", (1280, 256), 6, Kind::Ham6, sh, false);
    add(e, "amiga-ham8", "HAM8 320x256, 262,144 colours", (320, 256), 8, Kind::Ham8, lo, false);
    add(e, "amiga-ham8-interlace", "HAM8 interlace 320x512, 262,144 colours", (320, 512), 8, Kind::Ham8, lo_i, false);
    add(e, "amiga-ham8-hires", "HAM8 Hi-Res 640x256, 262,144 colours", (640, 256), 8, Kind::Ham8, hi, false);
    add(e, "amiga-ham8-hires-interlace", "HAM8 Hi-Res interlace 640x512, 262,144 colours", (640, 512), 8, Kind::Ham8, hi_i, false);
    add(e, "amiga-ham8-superhires", "HAM8 Super-Hires 1280x256, 262,144 colours", (1280, 256), 8, Kind::Ham8, sh, false);
    add(e, "amiga-ham8-superhires-interlace", "HAM8 Super-Hires interlace 1280x512, 262,144 colours", (1280, 512), 8, Kind::Ham8, sh_i, false);
    // AAA's own, for a VGA monitor but for one: HAM with whole guns, chunky pixels of 4, 8 and 24 bits, and sprites.
    // 1024x768 is only there where a line of it is short enough for the bus.
    let a = "Amiga AAA";
    add(a, "amiga-aaa-ham10", "HAM10 640x480, 16.7 million colours", (640, 480), 10, Kind::Ham10, 1.0, false);
    add(a, "amiga-aaa-ham10-800", "HAM10 800x560, 16.7 million colours", (800, 560), 10, Kind::Ham10, 1.0, false);
    add(a, "amiga-aaa-ham10-320", "HAM10 320x240, 16.7 million colours", (320, 240), 10, Kind::Ham10, 1.0, false);
    add(a, "amiga-aaa-ham10-pal", "HAM10 320x256, 16.7 million colours (PAL)", (320, 256), 10, Kind::Ham10, lo, false);
    add(a, "amiga-aaa-ham8", "HAM8 640x480, 262,144 colours", (640, 480), 8, Kind::Ham8, 1.0, false);
    add(a, "amiga-aaa-true", "Chunky 640x480, 24-bit colour", (640, 480), 0, Kind::TrueColour, 1.0, false);
    add(a, "amiga-aaa-true-320", "Chunky 320x240, 24-bit colour", (320, 240), 0, Kind::TrueColour, 1.0, false);
    add(a, "amiga-aaa-32k", "Chunky 640x480, 16 bits, 32,768 colours", (640, 480), 0, Kind::TrueColour, 1.0, false);
    add(a, "amiga-aaa-32k-800", "Chunky 800x560, 16 bits, 32,768 colours", (800, 560), 0, Kind::TrueColour, 1.0, false);
    add(a, "amiga-aaa-32k-320", "Chunky 320x240, 16 bits, 32,768 colours", (320, 240), 0, Kind::TrueColour, 1.0, false);
    add(a, "amiga-aaa-256", "Chunky 640x480, 256 colours", (640, 480), 8, Kind::Indexed, 1.0, false);
    add(a, "amiga-aaa-256-320", "Chunky 320x240, 256 colours", (320, 240), 8, Kind::Indexed, 1.0, false);
    add(a, "amiga-aaa-256-800", "Chunky 800x560, 256 colours", (800, 560), 8, Kind::Indexed, 1.0, false);
    add(a, "amiga-aaa-256-1024", "Chunky 1024x768, 256 colours", (1024, 768), 8, Kind::Indexed, 1.0, false);
    add(a, "amiga-aaa-16", "Chunky 640x480, 16 colours", (640, 480), 4, Kind::Indexed, 1.0, false);
    add(a, "amiga-aaa-16-1024", "Chunky 1024x768, 16 colours", (1024, 768), 4, Kind::Indexed, 1.0, false);
    add(a, "amiga-aaa-packlut", "PackLut 640x480, 256 colours, two to each 4x4", (640, 480), 8, Kind::Indexed, 1.0, false);
    for (id, name, w) in [("amiga-aaa-sprite-32", "Sprite 32 wide, 15 colours", 32), ("amiga-aaa-sprite-64", "Sprite 64 wide, 15 colours", 64), ("amiga-aaa-sprite-128", "Sprite 128 wide, 15 colours", 128)] {
        add(a, id, name, (w, w), 4, Kind::Indexed, 1.0, false);
    }
    for f in v.iter_mut().filter(|f| f.group == a) {
        if f.id == "amiga-aaa-packlut" {
            f.cells = Some(CellRule { width: 4, height: 4, max: 2, shared_bright: false, background: false, banks: None });
        } else if f.id.starts_with("amiga-aaa-32k") {
            f.depth = 5;
        } else if f.id.starts_with("amiga-aaa-sprite") {
            f.transparent = Some(0);
            f.starts_clear = true;
        }
    }
    v
}

fn ega_pool() -> Vec<Rgb> {
    (0..64u8)
        .map(|i| {
            let level = |hi: u8, lo: u8| (hi * 2 + lo) * 85;
            [level(i >> 2 & 1, i >> 5 & 1), level(i >> 1 & 1, i >> 4 & 1), level(i & 1, i >> 3 & 1)]
        })
        .collect()
}

/// The sixteen colours of CGA, and the sixteen EGA starts with out of its 64.
fn cga16() -> Vec<Rgb> {
    [0, 1, 2, 3, 4, 5, 20, 7, 56, 57, 58, 59, 60, 61, 62, 63].iter().map(|&i| ega_pool()[i]).collect()
}

fn pc() -> Vec<Format> {
    let cga = |id, name, colours: [Rgb; 3]| {
        let mut f = base(id, "PC", name, 320, 200, 4, 8);
        f.palette = vec![[0, 0, 0], colours[0], colours[1], colours[2]];
        f.fixed = true;
        f.free = vec![0];
        f.aspect = four_three(320, 200);
        f
    };
    let mut v = vec![
        cga("pc-cga-0-low", "CGA 320x200, 4 colours (palette 0, low intensity)", [[0, 170, 0], [170, 0, 0], [170, 85, 0]]),
        cga("pc-cga-0-high", "CGA 320x200, 4 colours (palette 0, high intensity)", [[85, 255, 85], [255, 85, 85], [255, 255, 85]]),
        cga("pc-cga-1-low", "CGA 320x200, 4 colours (palette 1, low intensity)", [[0, 170, 170], [170, 0, 170], [170, 170, 170]]),
        cga("pc-cga-1-high", "CGA 320x200, 4 colours (palette 1, high intensity)", [[85, 255, 255], [255, 85, 255], [255, 255, 255]]),
        // The unofficial palette that setting the colour burst bit gives: cyan, red and white.
        cga("pc-cga-5-low", "CGA mode 5 320x200, 4 colours (cyan, red, white, low intensity)", [[0, 170, 170], [170, 0, 0], [170, 170, 170]]),
        cga("pc-cga-5-high", "CGA mode 5 320x200, 4 colours (cyan, red, white, high intensity)", [[85, 255, 255], [255, 85, 85], [255, 255, 255]]),
    ];
    for f in v.iter_mut().skip(4) {
        f.pool = cga16();
    }
    let ega16 = cga16();
    for (id, name, w, h) in [("pc-ega-320", "EGA 320x200, 16 of 64 colours", 320, 200), ("pc-ega-640", "EGA 640x350, 16 of 64 colours", 640, 350)] {
        let mut f = base(id, "PC", name, w, h, 16, 2);
        f.palette = ega16.clone();
        f.pool = ega_pool();
        f.planes = 4;
        f.aspect = four_three(w, h);
        v.push(f);
    }
    let mut vga = base("pc-vga-13h", "PC", "VGA mode 13h 320x200, 256 colours", 320, 200, 256, 6);
    vga.aspect = four_three(320, 200);
    v.push(vga);
    v.push(base("pc-vga-modex", "PC", "VGA mode X 320x240, 256 colours", 320, 240, 256, 6));
    v.push(base("pc-svga", "PC", "SVGA 640x480, 256 colours", 640, 480, 256, 6));
    v.extend(pc_mono());
    v.extend(pc_colour_cards());
    v.extend(pcjr_tandy());
    v
}

/// A fixed two-colour (or few-colour) picture: the colours can't be changed, except the places in `free`.
fn mono_card(id: &'static str, group: &'static str, name: &'static str, (w, h): (usize, usize), palette: Vec<Rgb>) -> Format {
    let mut f = base(id, group, name, w, h, palette.len(), 8);
    f.palette = palette;
    f.fixed = true;
    f.aspect = four_three(w, h);
    f
}

/// The monochrome cards and screens of the PC: Hercules and its three phosphors, CGA's hi-res, the Olivetti M24's,
/// EGA's monochrome mode, MCGA and VGA's two-colour modes.
fn pc_mono() -> Vec<Format> {
    let g = "PC: mono";
    let phosphor = |id, name, colour: Rgb| mono_card(id, g, name, (720, 348), vec![[0, 0, 0], colour]);
    let mut v = vec![
        phosphor("pc-hercules-green", "Hercules 720x348, 2 colours (green phosphor)", [51, 255, 51]),
        phosphor("pc-hercules-amber", "Hercules 720x348, 2 colours (amber phosphor)", [255, 176, 0]),
        phosphor("pc-hercules-white", "Hercules 720x348, 2 colours (white phosphor)", [235, 235, 235]),
    ];
    // CGA's hi-res: black and one of the sixteen colours, the foreground, which can be chosen.
    let mut cga = mono_card("pc-cga-640", g, "CGA 640x200, 2 colours (black and a colour of your choice)", (640, 200), vec![[0, 0, 0], [255, 255, 255]]);
    cga.pool = cga16();
    cga.free = vec![1];
    v.push(cga);
    v.push(mono_card("pc-olivetti-m24", g, "Olivetti M24 / AT&T 6300 640x400, 2 colours", (640, 400), vec![[0, 0, 0], [255, 255, 255]]));
    // EGA's monochrome mode: black, normal, blinking (shown as normal) and intense.
    v.push(mono_card("pc-ega-mono", g, "EGA monochrome 640x350 (black, normal, intense; blinking shown as normal)", (640, 350), vec![[0, 0, 0], [40, 200, 40], [40, 200, 40], [120, 255, 120]]));
    // MCGA and VGA's two-colour modes: the two colours are chosen from 262,144 (six bits for each of red, green, blue).
    for (id, name) in [("pc-mcga-640", "MCGA 640x480, 2 colours of 262,144"), ("pc-vga-11h", "VGA mode 11h 640x480, 2 colours of 262,144")] {
        let mut f = base(id, g, name, 640, 480, 2, 6);
        f.palette = vec![[0, 0, 0], [255, 255, 255]];
        f.aspect = 1.0;
        v.push(f);
    }
    // CGA hi-res as an NTSC composite monitor shows it: one bit a pixel, four make a colour.
    let mut comp = mono_card("pc-cga-composite", g, "CGA composite 640x200, shown in artifact colours", (640, 200), vec![[0, 0, 0], [255, 255, 255]]);
    comp.composite = true;
    v.push(comp);
    v
}

/// The cards with 16 colours beyond CGA and EGA: Hercules InColor, Plantronics ColorPlus, the Amstrad PC1512, VGA's mode 12h.
fn pc_colour_cards() -> Vec<Format> {
    let g = "PC: colour cards";
    let mut v = Vec::new();
    let mut ega_pooled = |id, name, w, h, planes: u8, depth: u8| {
        let mut f = base(id, g, name, w, h, 16, depth);
        f.palette = cga16();
        f.pool = if depth == 6 { Vec::new() } else { ega_pool() };
        f.planes = planes;
        f.aspect = four_three(w, h);
        v.push(f);
    };
    ega_pooled("pc-hercules-incolor", "Hercules InColor 720x348, 16 of 64 colours", 720, 348, 4, 2);
    ega_pooled("pc-vga-12h", "VGA mode 12h 640x480, 16 of 262,144 colours", 640, 480, 4, 6);
    // The ColorPlus keeps CGA's sixteen colours and a second pair of planes.
    let plus = |id, name, w, colours: usize| {
        let mut f = base(id, g, name, w, 200, colours, 8);
        f.palette = if colours == 16 { cga16() } else { vec![[0, 0, 0], cga16()[11], cga16()[13], cga16()[15]] };
        f.pool = cga16();
        f.aspect = four_three(w, 200);
        f
    };
    v.push(plus("pc-plantronics-320", "Plantronics ColorPlus 320x200, 16 colours", 320, 16));
    v.push(plus("pc-plantronics-640", "Plantronics ColorPlus 640x200, 4 of 16 colours", 640, 4));
    let mut pc1512 = base("pc-amstrad-pc1512", g, "Amstrad PC1512 640x200, 16 colours", 640, 200, 16, 8);
    pc1512.palette = cga16();
    pc1512.fixed = true;
    pc1512.aspect = four_three(640, 200);
    v.push(pc1512);
    v
}

/// The IBM PCjr and Tandy 1000: sixteen colours chosen from CGA's sixteen.
fn pcjr_tandy() -> Vec<Format> {
    let g = "IBM PCjr and Tandy";
    let make = |id, name, w, colours: usize| {
        let mut f = base(id, g, name, w, 200, colours, 8);
        f.palette = if colours == 16 { cga16() } else { vec![[0, 0, 0], cga16()[11], cga16()[13], cga16()[15]] };
        f.pool = cga16();
        f.aspect = four_three(w, 200);
        f
    };
    vec![
        make("pc-tandy-160", "PCjr / Tandy 160x200, 16 colours", 160, 16),
        make("pc-tandy-320", "PCjr / Tandy 320x200, 16 colours", 320, 16),
        make("pc-tandy-640", "PCjr / Tandy 640x200, 4 of 16 colours", 640, 4),
        // The text-mode trick: each character is a half block, so a pair of pixels, 80 characters by 100 rows.
        {
            let mut f = make("pc-cga-160", "CGA 160x100, 16 colours (the text-mode trick)", 160, 16);
            f.height = 100;
            f.aspect = four_three(160, 100);
            f.fixed = true;
            f.pool = Vec::new();
            f
        },
    ]
}

/// The 256 colours of eight-bit colour with three bits of red and green and two of blue.
fn rgb332() -> Vec<Rgb> {
    (0..=255u16).map(|i| [((i >> 5 & 7) * 255 / 7) as u8, ((i >> 2 & 7) * 255 / 7) as u8, ((i & 3) * 255 / 3) as u8]).collect()
}

fn arcade() -> Vec<Format> {
    let make = |id, name, w, h, size_fixed| {
        let mut f = base(id, "Arcade", name, w, h, 256, 8);
        f.palette = rgb332();
        f.fixed = true;
        // Colour 0 is the one that shows nothing, for sprites; it can be changed to another.
        f.transparent = Some(0);
        f.size_fixed = size_fixed;
        f
    };
    // The boards before them. Upright screens are drawn as they're seen: a 4:3 monitor turned on its side.
    let upright = |w: usize, h: usize| 3.0 * h as f32 / (4.0 * w as f32);
    let mut mono = base("arcade-mono", "Arcade", "Black and white bitmap 224x256, an upright screen (late 1970s)", 224, 256, 2, 8);
    mono.palette = vec![[0, 0, 0], [255, 255, 255]];
    mono.fixed = true;
    mono.aspect = upright(224, 256);
    // A black and white screen seen through bands of coloured film: each band of 8 lines is black and one colour.
    let mut overlay = base("arcade-mono-overlay", "Arcade", "Black and white bitmap 224x256 under coloured film, one colour to each 8 lines", 224, 256, 8, 8);
    overlay.palette = vec![[0, 0, 0], [255, 255, 255], [255, 40, 40], [40, 255, 40], [60, 120, 255], [255, 255, 40], [40, 255, 255], [255, 60, 255]];
    overlay.aspect = upright(224, 256);
    overlay.cells = Some(CellRule { width: 224, height: 8, max: 1, shared_bright: false, background: true, banks: None });
    // A colour PROM: a few colours chosen from 3-3-2 RGB when the board was made, and each 8x8 tile or 16x16 sprite
    // in 3 of them and black (which is see-through on a sprite).
    let prom = |id, name, w: usize, h: usize, cell: usize, size_fixed| {
        let mut f = base(id, "Arcade", name, w, h, 16, 8);
        f.pool = rgb332();
        f.aspect = if w < h { upright(w, h) } else { four_three(w, h) };
        f.cells = Some(CellRule { width: cell, height: cell, max: 3, shared_bright: false, background: true, banks: None });
        f.transparent = Some(0);
        f.size_fixed = size_fixed;
        f
    };
    // Palette RAM: 16 palettes of 16 in 12-bit colour, each 16x16 tile or sprite in one of them (15 and see-through).
    let sixteen = |id, name, w: usize, h: usize, size_fixed| {
        let mut f = base(id, "Arcade", name, w, h, 256, 4);
        f.aspect = four_three(w, h);
        f.cells = Some(CellRule { width: 16, height: 16, max: 15, shared_bright: false, background: true, banks: Some((16, 16)) });
        f.transparent = Some(0);
        f.size_fixed = size_fixed;
        f
    };
    vec![
        mono,
        overlay,
        prom("arcade-prom-224x288", "Colour PROM 224x288, an upright screen: 16 of 256 colours, 3 and black per 8x8 tile (early 1980s)", 224, 288, 8, true),
        prom("arcade-prom-sprites", "Colour PROM sprite sheet: 3 colours and see-through per 16x16 sprite", 256, 256, 16, false),
        sixteen("arcade-16-384x224", "Palettes 384x224: 16 palettes of 15 and see-through from 4096 colours, one per 16x16 tile (late 1980s)", 384, 224, true),
        sixteen("arcade-16-320x224", "Palettes 320x224: 16 palettes of 15 and see-through from 4096 colours, one per 16x16 tile", 320, 224, true),
        make("arcade-256x224", "Screen 256x224, 8-bit colour", 256, 224, true),
        make("arcade-320x240", "Screen 320x240, 8-bit colour", 320, 240, true),
        make("arcade-sprites-16", "Sprite sheet, 16x16 frames, 8-bit colour", 256, 256, false),
        make("arcade-sprites-32", "Sprite sheet, 32x32 frames, 8-bit colour", 256, 256, false),
    ]
}

fn c64() -> Vec<Format> {
    use crate::c64_gfx::{PIXEL_ASPECT, Palette as C64Palette};
    let pepto = C64Palette::Pepto.colours().to_vec();
    let make = |id, name, w, h, aspect, rule: CellRule, size_fixed| {
        let mut f = base(id, "Commodore 64", name, w, h, 16, 8);
        f.palette = pepto.clone();
        f.fixed = true;
        f.aspect = aspect;
        f.cells = Some(rule);
        f.size_fixed = size_fixed;
        f
    };
    let hires = CellRule { width: 8, height: 8, max: 2, shared_bright: false, background: false, banks: None };
    let multi = CellRule { width: 4, height: 8, max: 3, shared_bright: false, background: true, banks: None };
    let sprite = CellRule { width: 12, height: 21, max: 3, shared_bright: false, background: true, banks: None };
    vec![
        make("c64-hires", "Hires 320x200, 2 colours per 8x8", 320, 200, PIXEL_ASPECT, hires, true),
        make("c64-multicolour", "Multicolour 160x200, 3 colours and a background per 4x8", 160, 200, PIXEL_ASPECT * 2.0, multi, true),
        make("c64-sprite-multicolour", "Multicolour sprite 12x21", 12, 21, PIXEL_ASPECT * 2.0, sprite, true),
    ]
}

fn spectrum() -> Vec<Format> {
    let cells = |height| CellRule { width: 8, height, max: 2, shared_bright: true, background: false, banks: None };
    let make = |id, name, rule: CellRule| {
        let mut f = base(id, "ZX Spectrum", name, 256, 192, 16, 8);
        f.palette = crate::retro_convert::SPECTRUM.to_vec();
        f.fixed = true;
        f.cells = Some(rule);
        f
    };
    vec![make("zx-spectrum", "Screen 256x192, INK and PAPER per 8x8", cells(8)), make("zx-timex-hicolour", "Timex hi-colour 256x192, INK and PAPER per 8x1", cells(1))]
}

fn next() -> Vec<Format> {
    use crate::next_screen::{NextMode, rgb};
    // The colours the Next starts with: eight bits as red, green and blue, with the ninth (blue's lowest) made of the
    // two bits of blue.
    let colour = |i: u16| {
        let blue = (i & 3) << 1 | ((i >> 1 & 1) | (i & 1));
        rgb((i >> 5 & 7) << 6 | (i >> 2 & 7) << 3 | blue)
    };
    let ids = ["next-layer2-256", "next-layer2-320", "next-layer2-640", "next-lores"];
    let mut v: Vec<Format> = NextMode::ALL
        .iter()
        .zip(ids)
        .map(|(&mode, id)| {
            let (w, h) = mode.size();
            let mut f = base(id, "ZX Spectrum Next", mode.name(), w, h, mode.colours(), 3);
            f.palette = (0..mode.colours() as u16).map(colour).collect();
            f.aspect = mode.aspect();
            f
        })
        .collect();
    let mut sprite = base("next-sprite", "ZX Spectrum Next", "Sprite 16x16, 256 colours", 16, 16, 256, 3);
    sprite.palette = (0..256u16).map(colour).collect();
    sprite.transparent = Some(0xE3);
    sprite.size_fixed = false;
    v.push(sprite);
    v
}

fn atari_st() -> Vec<Format> {
    let mut low = base("st-low", "Atari ST", "ST low 320x200, 16 of 512 colours", 320, 200, 16, 3);
    low.aspect = four_three(320, 200);
    let mut ste = base("ste-low", "Atari ST", "STE low 320x200, 16 of 4096 colours", 320, 200, 16, 4);
    ste.aspect = four_three(320, 200);
    let mut medium = base("st-medium", "Atari ST", "ST medium 640x200, 4 of 512 colours", 640, 200, 4, 3);
    medium.aspect = four_three(640, 200);
    let mut high = base("st-high", "Atari ST", "ST high 640x400, black and white", 640, 400, 2, 3);
    high.aspect = four_three(640, 400);
    high.palette = vec![[255, 255, 255], [0, 0, 0]];
    high.planes = 1;
    let mut falcon = base("falcon-256", "Atari ST", "Falcon 320x240, 256 colours", 320, 240, 256, 6);
    // The ST's modes are set by the video chip, not chosen by depth: low is 4 planes and medium 2, so no Depth choice.
    (low.planes, ste.planes, medium.planes, falcon.planes) = (4, 4, 2, 8);
    vec![low, ste, medium, high, falcon]
}

fn cpc() -> Vec<Format> {
    let mut mode0 = base("cpc-mode0", "Amstrad CPC", "Mode 0 160x200, 16 of 27 colours", 160, 200, 16, 8);
    mode0.aspect = four_three(160, 200);
    let mut mode1 = base("cpc-mode1", "Amstrad CPC", "Mode 1 320x200, 4 of 27 colours", 320, 200, 4, 8);
    mode1.aspect = four_three(320, 200);
    for f in [&mut mode0, &mut mode1] {
        f.pool = crate::retro_convert::CPC.to_vec();
    }
    vec![mode0, mode1]
}

fn msx_bbc_atari8() -> Vec<Format> {
    let mut msx = base("msx-screen2", "MSX, BBC Micro, Atari 8-bit", "MSX screen 2 256x192, 2 colours per 8x1", 256, 192, 16, 8);
    msx.palette = crate::retro_convert::TMS9918.to_vec();
    msx.fixed = true;
    msx.cells = Some(CellRule { width: 8, height: 1, max: 2, shared_bright: false, background: false, banks: None });
    let bbc = |id, name, w, colours| {
        let mut f = base(id, "MSX, BBC Micro, Atari 8-bit", name, w, 256, colours, 8);
        f.pool = crate::retro_convert::BBC.to_vec();
        f.aspect = four_three(w, 256);
        f
    };
    let atari_pool: Vec<Rgb> = (0..128u8).map(|i| crate::pictures::atari8::colour((i >> 3) << 4 | (i & 7) << 1)).collect();
    let atari = |id, name, h| {
        let mut f = base(id, "MSX, BBC Micro, Atari 8-bit", name, 160, h, 4, 8);
        f.pool = atari_pool.clone();
        f.aspect = four_three(160, h);
        f
    };
    vec![
        msx,
        bbc("bbc-mode1", "BBC mode 1 320x256, 4 of 8 colours", 320, 4),
        bbc("bbc-mode2", "BBC mode 2 160x256, 8 colours", 160, 8),
        bbc("bbc-mode5", "BBC mode 5 160x256, 4 of 8 colours", 160, 4),
        atari("atari8-gr7", "Atari 8-bit graphics 7, 160x96, 4 of 128 colours", 96),
        atari("atari8-gr15", "Atari 8-bit graphics 15, 160x192, 4 of 128 colours", 192),
    ]
}

// The cell rules.

struct Ctx<'a> {
    rule: &'a CellRule,
    palette: &'a Palette,
    /// The colour every cell may have besides its own, if the format has one.
    background: Option<u8>,
}

impl Ctx<'_> {
    fn is_bg(&self, c: u8) -> bool {
        self.background == Some(c)
    }

    /// What makes two colours one in a cell: for the Spectrum's kind, normal and bright black are the same.
    fn key(&self, c: u8) -> u8 {
        if self.rule.shared_bright { c & 7 } else { c }
    }

    fn bright_ok(&self, set: &[u8], c: u8) -> bool {
        if !self.rule.shared_bright || c & 7 == 0 {
            return true;
        }
        set.iter().all(|&m| m & 7 == 0 || m >> 3 == c >> 3)
    }

    /// Whether the cell, having these colours, can also have `c`.
    fn accepts(&self, set: &[u8], c: u8) -> bool {
        if self.is_bg(c) {
            return true;
        }
        if !self.bright_ok(set, c) {
            return false;
        }
        set.iter().any(|&m| self.key(m) == self.key(c)) || set.len() < self.rule.max
    }

    fn add(&self, set: &mut Vec<u8>, c: u8) -> bool {
        if !self.accepts(set, c) {
            return false;
        }
        if !self.is_bg(c) && !set.iter().any(|&m| self.key(m) == self.key(c)) {
            set.push(c);
        }
        true
    }

    /// Adds a colour, or, where the cell has gone bright or normal and the colour is the other, its twin in the
    /// cell's brightness.
    fn add_or_counterpart(&self, set: &mut Vec<u8>, c: u8) {
        if !self.add(set, c)
            && self.rule.shared_bright
            && let Some(flag) = set.iter().find(|&&m| m & 7 != 0).map(|m| m >> 3)
        {
            self.add(set, (c & 7) | (flag << 3));
        }
    }

    fn valid(&self, cell: &[u8]) -> bool {
        let mut set = Vec::new();
        usage(cell).into_iter().all(|(c, _)| self.add(&mut set, c))
    }

    fn nearest(&self, c: u8, among: &[u8]) -> u8 {
        let mut all = among.to_vec();
        all.extend(self.background);
        if all.is_empty() { c } else { self.palette.nearest_of(self.palette.get(c), &all) }
    }

    /// A cell's pixels made legal: `before` is how it was, `after` how the stroke left it.
    fn fix(&self, clash: Clash, before: &[u8], after: &[u8]) -> Vec<u8> {
        if self.valid(after) {
            return after.to_vec();
        }
        let mut out = after.to_vec();
        match clash {
            Clash::Lock | Clash::Nearest => {
                // What the cell had, as far as its rule allows.
                let mut set = Vec::new();
                for (c, _) in usage(before) {
                    self.add(&mut set, c);
                }
                for i in 0..out.len() {
                    if after[i] == before[i] {
                        continue;
                    }
                    if self.add(&mut set, after[i]) {
                        continue;
                    }
                    out[i] = if clash == Clash::Lock { before[i] } else { self.nearest(after[i], &set) };
                }
            }
            Clash::Recolour => {
                // The stroke wins: its most used colour first, then what the cell had (the most used first), then
                // the stroke's other colours, as far as the rule allows. What is left over becomes the stroke's.
                let changed: Vec<u8> = (0..after.len()).filter(|&i| after[i] != before[i]).map(|i| after[i]).collect();
                let strokes = usage(&changed);
                let mut keep = Vec::new();
                let lead = strokes.iter().map(|&(c, _)| c).find(|&c| !self.is_bg(c));
                if let Some(c) = lead {
                    self.add(&mut keep, c);
                }
                for (c, _) in usage(before) {
                    self.add_or_counterpart(&mut keep, c);
                }
                for &(c, _) in &strokes {
                    self.add(&mut keep, c);
                }
                for p in &mut out {
                    if self.is_bg(*p) || keep.contains(p) {
                        continue;
                    }
                    *p = match keep.iter().find(|&&m| self.key(m) == self.key(*p)) {
                        Some(&m) => m,
                        None => lead.unwrap_or_else(|| self.nearest(*p, &keep)),
                    };
                }
            }
        }
        out
    }
}

/// The colours of a run of pixels with how many each has, the most first, then by colour.
fn usage(pixels: &[u8]) -> Vec<(u8, usize)> {
    let mut count = [0usize; 256];
    for &p in pixels {
        count[usize::from(p)] += 1;
    }
    let mut v: Vec<(u8, usize)> = (0..=255u8).filter(|&c| count[usize::from(c)] > 0).map(|c| (c, count[usize::from(c)])).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

/// Makes every cell the stroke touched legal. `before` and `after` are the seen indexes of the whole picture before
/// and after the stroke; `after` is changed to the legal picture, and what was changed is returned as (x, y, index).
pub fn enforce(rule: &CellRule, clash: Clash, palette: &Palette, background: u8, (w, h): (usize, usize), before: &[u8], after: &mut [u8], dirty: Rect) -> Vec<(i32, i32, u8)> {
    let dirty = dirty.intersect(Rect::new(0, 0, w as i32, h as i32));
    if dirty.is_empty() {
        return Vec::new();
    }
    let ctx = Ctx { rule, palette, background: rule.background.then_some(background) };
    let banked = rule.banks.is_some();
    let (cw, ch) = (rule.width as i32, rule.height as i32);
    let mut out = Vec::new();
    for cy in dirty.y0 / ch..=(dirty.y1 - 1) / ch {
        for cx in dirty.x0 / cw..=(dirty.x1 - 1) / cw {
            let (x0, y0) = (cx * cw, cy * ch);
            let (x1, y1) = ((x0 + cw).min(w as i32), (y0 + ch).min(h as i32));
            let places: Vec<usize> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| y as usize * w + x as usize)).collect();
            let b: Vec<u8> = places.iter().map(|&i| before[i]).collect();
            let a: Vec<u8> = places.iter().map(|&i| after[i]).collect();
            if a == b {
                continue;
            }
            let fixed = if banked { super::banks::fix(rule, clash, palette, ctx.background, &b, &a) } else { ctx.fix(clash, &b, &a) };
            for (k, &i) in places.iter().enumerate() {
                if fixed[k] != a[k] {
                    after[i] = fixed[k];
                    out.push(((i % w) as i32, (i / w) as i32, fixed[k]));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(id: &str) -> (Format, Palette, Vec<u8>) {
        let f = preset(id).unwrap();
        let p = f.new_palette();
        let n = f.width * f.height;
        (f, p, vec![0; n])
    }

    /// What `enforce` makes of a stroke that sets these pixels, on a picture that starts as `start`.
    fn stroke(id: &str, clash: Clash, start: &[u8], paint: &[((usize, usize), u8)], background: u8) -> Vec<u8> {
        let (f, p, mut before) = picture(id);
        before.copy_from_slice(start);
        let mut after = before.clone();
        for &((x, y), c) in paint {
            after[y * f.width + x] = c;
        }
        let rule = f.cells.unwrap();
        enforce(&rule, clash, &p, background, (f.width, f.height), &before, &mut after, Rect::new(0, 0, f.width as i32, f.height as i32));
        after
    }

    #[test]
    fn each_preset_has_the_size_aspect_and_palette_expected() {
        let spectrum = preset("zx-spectrum").unwrap();
        assert_eq!((spectrum.width, spectrum.height, spectrum.colours()), (256, 192, 16));
        let p = spectrum.new_palette();
        assert_eq!(p.get(2), [0xD7, 0, 0]);
        assert_eq!(p.get(10), [0xFF, 0, 0]);
        assert!(p.is_locked(5));
        let c64 = preset("c64-multicolour").unwrap();
        assert_eq!((c64.width, c64.height), (160, 200));
        assert!((c64.aspect - 0.9365 * 2.0).abs() < 1e-4);
        assert_eq!(c64.new_palette().get(0), [0, 0, 0]);
        let hires = preset("c64-hires").unwrap();
        assert_eq!(hires.cells.unwrap().width, 8);
        let ehb = preset("amiga-ehb").unwrap();
        assert_eq!((ehb.colours(), ehb.new_palette().len()), (64, 64));
        assert_eq!(ehb.kind, Kind::HalfBright);
        let ham = preset("amiga-ham6").unwrap();
        assert_eq!((ham.kind, ham.new_palette().len(), ham.depth), (Kind::Ham6, 16, 4));
        let aga = preset("amiga-aga-lores").unwrap();
        assert_eq!((aga.new_palette().len(), aga.depth), (256, 8));
        let ntsc = preset("amiga-lores-ntsc").unwrap();
        assert_eq!((ntsc.width, ntsc.height), (320, 200));
        let hi = preset("amiga-hires").unwrap();
        assert_eq!(hi.aspect, 0.5);
        let il = preset("amiga-aga-interlace").unwrap();
        assert_eq!((il.width, il.height, il.aspect), (640, 512, 1.0));
        let st = preset("st-low").unwrap();
        assert_eq!((st.depth, st.new_palette().len()), (3, 16));
        assert!(preset("ste-low").unwrap().depth == 4);
        let cpc = preset("cpc-mode0").unwrap();
        assert_eq!((cpc.new_palette().len(), cpc.pool.len()), (16, 27));
        // Colours chosen for a machine with a list are from the list.
        assert!(cpc.new_palette().colours.iter().all(|c| cpc.pool.contains(c)));
        let msx = preset("msx-screen2").unwrap();
        assert_eq!((msx.cells.unwrap().height, msx.cells.unwrap().max), (1, 2));
        assert_eq!(preset("zx-timex-hicolour").unwrap().cells.unwrap().height, 1);
    }

    #[test]
    fn the_amiga_is_two_machines_with_their_own_limits() {
        let groups = Format::groups();
        assert!(groups.contains(&"Amiga OCS/ECS") && groups.contains(&"Amiga AGA") && !groups.contains(&"Amiga"));
        let most = |id: &str| preset(id).unwrap().max_planes;
        for (id, planes) in [("amiga-lores-pal", 5), ("amiga-lores-ntsc", 5), ("amiga-lores-interlace", 5), ("amiga-hires", 4), ("amiga-hires-interlace", 4), ("amiga-ecs-superhires", 2), ("amiga-ecs-productivity", 2)] {
            let f = preset(id).unwrap();
            assert_eq!((f.max_planes, f.planes, f.group, f.depth), (planes, planes, "Amiga OCS/ECS", 4), "{id}");
            assert_eq!(f.colours(), 1 << planes, "{id}");
        }
        assert_eq!(preset("amiga-ecs-productivity").unwrap().aspect, 1.0);
        assert_eq!((preset("amiga-ecs-superhires").unwrap().width, preset("amiga-lores-interlace").unwrap().height), (1280, 512));
        for f in Format::presets().into_iter().filter(|f| f.group == "Amiga AGA") {
            assert_eq!(f.depth, 8, "{}", f.id);
            if f.kind == Kind::Indexed {
                assert_eq!((most(f.id), f.colours()), (8, 256), "{}", f.id);
            }
        }
        assert_eq!(preset("amiga-aga-ehb").unwrap().colours(), 64);
        let ten = preset("amiga-aaa-ham10").unwrap();
        assert_eq!((ten.group, ten.kind, ten.planes, ten.depth, ten.new_palette().len()), ("Amiga AAA", Kind::Ham10, 10, 8, 256));
        let deep = preset("amiga-aaa-true").unwrap();
        assert_eq!((deep.kind, deep.width, deep.height, deep.aspect), (Kind::TrueColour, 640, 480, 1.0));
        assert_eq!(Format::presets().iter().filter(|f| f.group == "Amiga AAA" && f.kind == Kind::Indexed && f.colours() == 256).count(), 5);
        assert_eq!(preset("amiga-aaa-packlut").unwrap().cells.map(|c| (c.width, c.height, c.max)), Some((4, 4, 2)));
        assert_eq!(preset("amiga-aaa-sprite-128").unwrap().new_palette().transparent, Some(0));
        assert_eq!(preset("amiga-ham8").unwrap().group, "Amiga AGA");
        assert_eq!(preset("amiga-ham6").unwrap().group, "Amiga OCS/ECS");
        // Every id a recent list may hold from before still resolves.
        for id in ["amiga-lores-pal", "amiga-lores-ntsc", "amiga-ehb", "amiga-ham6", "amiga-hires", "amiga-hires-interlace", "amiga-aga-lores", "amiga-aga-hires", "amiga-aga-interlace", "amiga-ham8"] {
            assert!(preset(id).is_some(), "{id}");
        }
    }

    #[test]
    fn a_chosen_depth_sets_the_planes_and_the_palette() {
        let f = preset("amiga-lores-pal").unwrap().with_planes(3);
        assert_eq!((f.planes, f.colours(), f.new_palette().len(), f.depth), (3, 8, 8, 4));
        assert_eq!(preset("amiga-lores-pal").unwrap().with_planes(1).colours(), 2);
        // More than the mode has is the most it has.
        assert_eq!(preset("amiga-hires").unwrap().with_planes(5).planes, 4);
        assert_eq!(preset("amiga-aga-lores").unwrap().with_planes(7).colours(), 128);
        // HAM and Extra Halfbrite have a fixed depth, and so do the other machines.
        for id in ["amiga-ham6", "amiga-ham8", "amiga-ehb", "amiga-aga-ehb", "st-low", "pc-ega-320"] {
            let f = preset(id).unwrap();
            assert!(!f.depth_choosable(), "{id}");
            assert_eq!(f.with_planes(2), f, "{id}");
        }
        assert_eq!((preset("amiga-ham6").unwrap().planes, preset("amiga-ham8").unwrap().planes), (6, 8));
    }

    #[test]
    fn amiga_sizes_are_whole_words_within_the_chip_sets_limits() {
        let f = preset("amiga-lores-pal").unwrap();
        assert_eq!((f.with_size(321, 100).width, f.with_size(1, 1).width), (336, 16));
        assert_eq!(f.with_size(320, 5000).height, 576);
        assert_eq!(preset("amiga-aga-lores").unwrap().with_size(320, 5000).height, 1024);
        assert_eq!(f.with_size(9000, 10).width, 2048);
        // Sheets and maps of other machines keep their old limits.
        assert_eq!(preset("arcade-sprites-16").unwrap().with_size(33, 5000).height, 4096);
        assert_eq!(preset("arcade-sprites-16").unwrap().with_size(33, 40).width, 33);
    }

    #[test]
    fn pc_and_arcade_presets() {
        let cga = preset("pc-cga-0-low").unwrap();
        assert_eq!((cga.width, cga.height, cga.colours()), (320, 200, 4));
        let p = cga.new_palette();
        assert_eq!(p.colours[1..], [[0, 170, 0], [170, 0, 0], [170, 85, 0]]);
        assert!(!p.is_locked(0) && p.is_locked(1));
        assert_eq!(preset("pc-cga-1-high").unwrap().palette[3], [255, 255, 255]);
        let ega = preset("pc-ega-320").unwrap();
        assert_eq!((ega.pool.len(), ega.new_palette().len(), ega.depth), (64, 16, 2));
        assert_eq!(ega.palette[6], [170, 85, 0]);
        assert_eq!(ega.palette[8], [85, 85, 85]);
        assert_eq!(preset("pc-ega-640").unwrap().height, 350);
        let vga = preset("pc-vga-13h").unwrap();
        assert_eq!((vga.new_palette().len(), vga.depth), (256, 6));
        assert_eq!((preset("pc-vga-modex").unwrap().height, preset("pc-svga").unwrap().width), (240, 640));
        let arcade = preset("arcade-256x224").unwrap();
        let p = arcade.new_palette();
        assert_eq!((p.len(), p.transparent, p.get(255), p.get(0b11100000)), (256, Some(0), [255, 255, 255], [255, 0, 0]));
        assert_eq!(p.get(0b00000011), [0, 0, 255]);
        assert_eq!((preset("arcade-sprites-32").unwrap().width, preset("arcade-320x240").unwrap().height), (256, 240));
        let sprite = preset("next-sprite").unwrap();
        assert_eq!((sprite.width, sprite.height, sprite.new_palette().transparent), (16, 16, Some(0xE3)));
        let l2 = preset("next-layer2-320").unwrap();
        assert_eq!((l2.width, l2.height), (320, 256));
        assert_eq!(l2.new_palette().get(0b11100000), [255, 0, 0]);
        assert_eq!(preset("next-layer2-640").unwrap().colours(), 16);
        assert_eq!(preset("next-lores").unwrap().width, 128);
    }

    #[test]
    fn presets_have_unique_ids() {
        let all = Format::presets();
        assert!(all.len() >= 40);
        let mut ids: Vec<&str> = all.iter().map(|f| f.id).collect();
        for f in &all {
            assert!(f.colours() >= 2 && (f.colours() >= 3 || f.group == "PC: mono" || f.id == "st-high" || f.id == "arcade-mono"), "{}", f.id);
            assert!(f.width > 0 && f.height > 0 && f.aspect > 0.0);
            assert_eq!(f.new_palette().len(), f.colours(), "{}", f.id);
            assert!(!f.group.is_empty() && !f.name.is_empty());
        }
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
        let groups = Format::groups();
        for g in ["Amiga OCS/ECS", "Amiga AGA", "PC", "Arcade", "Commodore 64", "ZX Spectrum", "ZX Spectrum Next", "Atari ST", "Amstrad CPC"] {
            assert!(groups.contains(&g), "{g}");
        }
    }

    #[test]
    fn hardware_fixes_a_spectrums_size_but_not_a_sheets() {
        let spec = preset("zx-spectrum").unwrap();
        assert_eq!(spec.with_size(10, 10).width, 256);
        assert_eq!(Format::custom(8, 8, 4).with_size(30, 40).height, 40);
        assert_eq!(preset("arcade-sprites-16").unwrap().with_size(64, 32).width, 64);
    }

    #[test]
    fn spectrum_stroke_across_a_cell_recolours_it() {
        // A cell of white paper (7) with black ink (0) pixels, and a stroke of red (2) across the middle.
        let mut start = vec![7u8; 256 * 192];
        start[..8].fill(0);
        let red: Vec<((usize, usize), u8)> = (0..8).map(|x| ((x, 4), 2)).collect();
        let out = stroke("zx-spectrum", Clash::Recolour, &start, &red, 0);
        let cell: Vec<u8> = (0..8).flat_map(|y| (0..8).map(move |x| (x, y))).map(|(x, y)| out[y * 256 + x]).collect();
        let mut colours = cell.clone();
        colours.sort();
        colours.dedup();
        // Red and white; the black ink (the less used) is now red too.
        assert_eq!(colours, vec![2, 7]);
        assert!(out[..8].iter().all(|&c| c == 2));
        assert!(out[4 * 256..4 * 256 + 8].iter().all(|&c| c == 2));
        // The cell beside it is as it was.
        assert_eq!(out[8], 7);
    }

    #[test]
    fn a_stroke_inside_the_limit_changes_nothing_extra() {
        let start = vec![7u8; 256 * 192];
        let out = stroke("zx-spectrum", Clash::Recolour, &start, &[((1, 1), 0), ((2, 1), 0)], 0);
        assert_eq!(out[256 + 1], 0);
        assert_eq!(out[256 + 2], 0);
        assert_eq!(out[0], 7);
    }

    #[test]
    fn spectrum_bright_is_shared_by_a_cell() {
        // Paper white (7) with one normal red (2) pixel; then bright blue (9) arrives: the cell goes bright.
        let mut start = vec![7u8; 256 * 192];
        start[0] = 2;
        let out = stroke("zx-spectrum", Clash::Recolour, &start, &[((3, 3), 9)], 0);
        let cell: Vec<u8> = (0..8).flat_map(|y| { let out = &out; (0..8).map(move |x| out[y * 256 + x]) }).collect();
        assert!(cell.iter().all(|&c| c == 9 || c == 15), "{cell:?}");
        assert_eq!(out[3 * 256 + 3], 9);
        assert_eq!(out[1], 15);
        // Black may be either: a cell of white with a black pixel, and bright red arrives.
        let mut start = vec![7u8; 256 * 192];
        start[0] = 0;
        let out = stroke("zx-spectrum", Clash::Recolour, &start, &[((3, 3), 10)], 0);
        let cell: Vec<u8> = (0..8).flat_map(|y| { let out = &out; (0..8).map(move |x| out[y * 256 + x]) }).collect();
        assert!(cell.iter().all(|&c| c == 10 || c == 15), "{cell:?}");
        // A stroke that keeps to one brightness is left alone.
        let mut start = vec![15u8; 256 * 192];
        start[0] = 0;
        let out = stroke("zx-spectrum", Clash::Recolour, &start, &[((3, 3), 8)], 0);
        assert_eq!(out[3 * 256 + 3], 8);
    }

    #[test]
    fn lock_refuses_a_third_colour_and_nearest_paints_the_nearest() {
        let mut start = vec![7u8; 256 * 192];
        start[..8].fill(0);
        // Dark red (2 is red) is a third colour in a cell of white and black.
        let paint = [((3, 5), 2u8)];
        let locked = stroke("zx-spectrum", Clash::Lock, &start, &paint, 0);
        assert_eq!(locked[5 * 256 + 3], 7);
        let nearest = stroke("zx-spectrum", Clash::Nearest, &start, &paint, 0);
        let got = nearest[5 * 256 + 3];
        assert!(got == 7 || got == 0);
        // Red is nearer black than white in Oklab? Whichever it is, it is one of the cell's own.
        let p = preset("zx-spectrum").unwrap().new_palette();
        assert_eq!(got, p.nearest_of(p.get(2), &[0, 7]));
        // With room, Lock lets a new colour in: a cell of white alone takes red.
        let plain = vec![7u8; 256 * 192];
        assert_eq!(stroke("zx-spectrum", Clash::Lock, &plain, &paint, 0)[5 * 256 + 3], 2);
    }

    #[test]
    fn c64_hires_allows_two_colours_per_cell() {
        let start = vec![0u8; 320 * 200];
        let out = stroke("c64-hires", Clash::Recolour, &start, &[((0, 0), 1), ((1, 0), 2), ((2, 0), 2)], 0);
        let mut colours: Vec<u8> = (0..8).flat_map(|y| { let out = &out; (0..8).map(move |x| out[y * 320 + x]) }).collect();
        colours.sort();
        colours.dedup();
        assert_eq!(colours.len(), 2);
        // The stroke's more used colour (2) is kept, and with the cell's old colour (0)...
        assert!(colours.contains(&2));
        // ...and the white (1) stroked once became the lead colour's.
        assert_eq!(out[0], 2);
        // The cell across the line (x = 8) is untouched.
        assert_eq!(out[8], 0);
    }

    #[test]
    fn c64_multicolour_allows_three_and_the_background() {
        let start = vec![0u8; 160 * 200];
        let paint = [((0, 0), 1u8), ((1, 0), 2), ((2, 0), 3)];
        let out = stroke("c64-multicolour", Clash::Recolour, &start, &paint, 0);
        // Background 0, plus three: all fit in a 4x8 cell.
        assert_eq!((out[0], out[1], out[2]), (1, 2, 3));
        // A fourth colour is too many: one of them gives way.
        let out = stroke("c64-multicolour", Clash::Recolour, &start, &[((0, 0), 1), ((1, 0), 2), ((2, 0), 3), ((3, 0), 4)], 0);
        let mut colours: Vec<u8> = (0..8).flat_map(|y| { let out = &out; (0..4).map(move |x| out[y * 160 + x]) }).collect();
        colours.sort();
        colours.dedup();
        assert_eq!(colours.len(), 4);
        assert!(colours.contains(&0));
        // The cell next door is separate (cells are 4 wide).
        let out = stroke("c64-multicolour", Clash::Recolour, &start, &[((3, 0), 1), ((4, 0), 2), ((5, 0), 3), ((6, 0), 4)], 0);
        assert_eq!((out[3], out[4], out[5], out[6]), (1, 2, 3, 4));
        // A different background colour is free in every cell.
        let mut s = vec![5u8; 160 * 200];
        s[0] = 1;
        let out = stroke("c64-multicolour", Clash::Lock, &s, &[((1, 0), 2), ((2, 0), 3), ((3, 0), 4)], 5);
        assert_eq!((out[1], out[2]), (2, 3));
        // The fourth non-background colour is refused: the pixel stays as it was.
        assert_eq!(out[3], 5);
    }

    #[test]
    fn msx_cells_are_eight_by_one() {
        let start = vec![1u8; 256 * 192];
        let out = stroke("msx-screen2", Clash::Recolour, &start, &[((0, 0), 4), ((1, 0), 5)], 0);
        // Row 0's first cell: 1, 4 and 5 is three colours, so two remain; the row below is untouched.
        let mut row: Vec<u8> = out[..8].to_vec();
        row.sort();
        row.dedup();
        assert_eq!(row.len(), 2);
        assert!(out[256..264].iter().all(|&c| c == 1));
        // Timex hi-colour is the same on the Spectrum's colours.
        let start = vec![7u8; 256 * 192];
        let out = stroke("zx-timex-hicolour", Clash::Recolour, &start, &[((0, 0), 0), ((1, 0), 2), ((2, 0), 4)], 0);
        let mut row: Vec<u8> = out[..8].to_vec();
        row.sort();
        row.dedup();
        assert_eq!(row.len(), 2);
        assert!(out[256..264].iter().all(|&c| c == 7));
    }

    #[test]
    fn enforcing_only_touches_cells_in_the_dirty_rectangle() {
        let (f, p, before) = picture("zx-spectrum");
        let mut after = before.clone();
        // Two cells each broken, but only the first is in the rectangle.
        for (x, c) in [(0usize, 1u8), (1, 2), (2, 3), (16, 1), (17, 2), (18, 3)] {
            after[x] = c;
        }
        let rule = f.cells.unwrap();
        let changes = enforce(&rule, Clash::Recolour, &p, 0, (256, 192), &before, &mut after, Rect::new(0, 0, 8, 8));
        assert!(!changes.is_empty());
        assert_eq!((after[16], after[17], after[18]), (1, 2, 3));
        assert!(changes.iter().all(|&(x, y, _)| x < 8 && y < 8));
    }

    /// The early boards: a black and white bitmap, the same under coloured film (one colour to each 8 lines), a colour
    /// PROM (3 colours and black to a tile, from 3-3-2 RGB) and palettes of 16 (15 and see-through to a 16x16 tile).
    #[test]
    fn the_early_arcade_boards_keep_to_their_colours() {
        let mono = preset("arcade-mono").unwrap();
        assert_eq!((mono.width, mono.height, mono.colours(), mono.fixed), (224, 256, 2, true));
        assert!(mono.aspect < 1.0, "an upright screen's pixels are narrower than tall");
        // Under the film each band of 8 lines takes one colour besides black: a second is put right.
        let film = preset("arcade-mono-overlay").unwrap();
        let rule = film.cells.unwrap();
        assert!((rule.width, rule.height, rule.max, rule.background) == (224, 8, 1, true) && rule.keeps_bits());
        let palette = film.new_palette();
        let before = vec![0u8; 224 * 256];
        let mut after = before.clone();
        after[10] = 2;
        after[20] = 3;
        enforce(&rule, Clash::Recolour, &palette, 0, (224, 256), &before, &mut after, Rect::new(0, 0, 224, 8));
        let band: std::collections::BTreeSet<u8> = after[..224 * 8].iter().copied().filter(|&c| c != 0).collect();
        assert_eq!(band.len(), 1, "one colour in the band");
        // The colour PROM: its colours come from 3-3-2 RGB, and a tile keeps to 3 and black.
        let prom = preset("arcade-prom-224x288").unwrap();
        assert_eq!((prom.width, prom.height, prom.pool.len(), prom.new_palette().len()), (224, 288, 256, 16));
        assert!(prom.new_palette().colours.iter().all(|c| prom.pool.contains(c)), "every colour one the PROM can hold");
        let rule = prom.cells.unwrap();
        let palette = prom.new_palette();
        let before = vec![0u8; 224 * 288];
        let mut after = before.clone();
        for (x, c) in [(0usize, 1u8), (1, 2), (2, 3), (3, 4), (4, 5)] {
            after[x] = c;
        }
        enforce(&rule, Clash::Recolour, &palette, 0, (224, 288), &before, &mut after, Rect::new(0, 0, 8, 8));
        let tile: std::collections::BTreeSet<u8> = (0..8).flat_map(|y| after[y * 224..y * 224 + 8].to_vec()).filter(|&c| c != 0).collect();
        assert!(tile.len() <= 3, "{tile:?}");
        // Palettes of 16: 15 colours and see-through in a tile are allowed, a 16th isn't; no bits are kept for them.
        let late = preset("arcade-16-384x224").unwrap();
        let rule = late.cells.unwrap();
        assert!(!rule.keeps_bits() && late.depth == 4 && late.new_palette().len() == 256);
        let palette = late.new_palette();
        let before = vec![0u8; 384 * 224];
        let mut fifteen = before.clone();
        for c in 1..=15u8 {
            fifteen[usize::from(c)] = c;
        }
        let mut sixteen = fifteen.clone();
        sixteen[384] = 16;
        let kept = fifteen.clone();
        enforce(&rule, Clash::Recolour, &palette, 0, (384, 224), &before, &mut fifteen, Rect::new(0, 0, 16, 16));
        assert_eq!(fifteen, kept, "15 colours fit");
        enforce(&rule, Clash::Recolour, &palette, 0, (384, 224), &before, &mut sixteen, Rect::new(0, 0, 16, 16));
        let tile: std::collections::BTreeSet<u8> = (0..16).flat_map(|y| sixteen[y * 384..y * 384 + 16].to_vec()).filter(|&c| c != 0).collect();
        assert!(tile.len() <= 15);
    }
}

//! LimAmp's looks. A skin is a set of picture sheets laid out as Winamp 2's classic skins lay them out (the layout
//! is documented by the community, e.g. Webamp's notes), so one way of drawing serves both: LimAmp's own skin, which
//! is drawn here in Limoniter's colours (the lemon), and classic `.wsz` skins the person has. A classic skin is
//! never bundled; a part it doesn't have is taken from LimAmp's own. No egui here.

use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    /// RGBA, row by row from the top.
    pub px: Vec<[u8; 4]>,
}

pub type Rgb = [u8; 3];
const fn rgba(c: Rgb) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

impl Image {
    pub fn new(w: usize, h: usize) -> Image {
        Image { w, h, px: vec![[0, 0, 0, 0]; w * h] }
    }

    pub fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = rgba(c);
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Option<[u8; 4]> {
        (x < self.w && y < self.h).then(|| self.px[y * self.w + x])
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// A one-point border, lit from the top left.
    pub fn bevel(&mut self, x: i32, y: i32, w: i32, h: i32, light: Rgb, dark: Rgb) {
        self.rect(x, y, w, 1, light);
        self.rect(x, y, 1, h, light);
        self.rect(x, y + h - 1, w, 1, dark);
        self.rect(x + w - 1, y, 1, h, dark);
    }

    pub fn vgrad(&mut self, x: i32, y: i32, w: i32, h: i32, top: Rgb, bottom: Rgb) {
        for i in 0..h {
            let t = if h > 1 { i as f32 / (h - 1) as f32 } else { 0.0 };
            let c = [0, 1, 2].map(|k| (f32::from(top[k]) * (1.0 - t) + f32::from(bottom[k]) * t).round() as u8);
            self.rect(x, y + i, w, 1, c);
        }
    }

    /// Text in LimAmp's small font: each letter 5 across (4 and a gap) and 6 down.
    pub fn text(&mut self, x: i32, y: i32, text: &str, c: Rgb) {
        for (i, ch) in text.chars().enumerate() {
            self.glyph(x + 5 * i as i32, y, ch, c);
        }
    }

    /// Text centred across `w` points from `x` (the letters' own width, the gap after the last one left out).
    pub fn text_centred(&mut self, x: i32, y: i32, w: i32, text: &str, c: Rgb) {
        self.text(x + (w - text_width(text)) / 2, y, text, c);
    }

    /// Text in the condensed font: each letter 3 across and 5 down, a gap of one.
    pub fn micro(&mut self, x: i32, y: i32, text: &str, c: Rgb) {
        for (i, ch) in text.chars().enumerate() {
            for (row, bits) in micro_rows(ch).iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        self.set(x + 4 * i as i32 + col, y + row as i32, c);
                    }
                }
            }
        }
    }

    pub fn glyph(&mut self, x: i32, y: i32, ch: char, c: Rgb) {
        for (row, bits) in glyph_rows(ch).iter().enumerate() {
            for col in 0..4 {
                if bits & (8 >> col) != 0 {
                    self.set(x + col, y + row as i32, c);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The font

/// Each character's rows, from the top, as the rows of a picture ('#' is lit), slash between rows.
const FONT: &[(char, &str)] = &[
    ('A', ".##./#..#/####/#..#/#..#"), ('B', "###./#..#/###./#..#/###."), ('C', ".###/#.../#.../#.../.###"), ('D', "###./#..#/#..#/#..#/###."),
    ('E', "####/#.../###./#.../####"), ('F', "####/#.../###./#.../#..."), ('G', ".###/#.../#.##/#..#/.###"), ('H', "#..#/#..#/####/#..#/#..#"),
    ('I', "###./.#../.#../.#../###."), ('J', "..##/...#/...#/#..#/.##."), ('K', "#..#/#.#./##../#.#./#..#"), ('L', "#.../#.../#.../#.../####"),
    ('M', "#..#/####/####/#..#/#..#"), ('N', "#..#/##.#/####/#.##/#..#"), ('O', ".##./#..#/#..#/#..#/.##."), ('P', "###./#..#/###./#.../#..."),
    ('Q', ".##./#..#/#..#/#.##/.###"), ('R', "###./#..#/###./#.#./#..#"), ('S', ".###/#.../.##./...#/###."), ('T', "###./.#../.#../.#../.#.."),
    ('U', "#..#/#..#/#..#/#..#/.##."), ('V', "#..#/#..#/#..#/.##./.##."), ('W', "#..#/#..#/####/####/#..#"), ('X', "#..#/.##./.##./.##./#..#"),
    ('Y', "#..#/#..#/.##./.#../.#.."), ('Z', "####/...#/.##./#.../####"),
    ('0', ".##./#..#/#..#/#..#/.##."), ('1', ".#../##../.#../.#../###."), ('2', ".##./#..#/..#./.#../####"), ('3', "###./...#/.##./...#/###."),
    ('4', "#..#/#..#/####/...#/...#"), ('5', "####/#.../###./...#/###."), ('6', ".##./#.../###./#..#/.##."), ('7', "####/...#/..#./.#../.#.."),
    ('8', ".##./#..#/.##./#..#/.##."), ('9', ".##./#..#/.###/...#/.##."),
    ('.', "..../..../..../..../.#.."), ('\u{2026}', "..../..../..../..../.#.."), (':', "..../.#../..../.#../...."), ('(', "..#./.#../.#../.#../..#."),
    (')', ".#../..#./..#./..#./.#.."), ('-', "..../..../.##./..../...."), ('\'', ".#../.#../..../..../...."), ('!', ".#../.#../.#../..../.#.."),
    ('_', "..../..../..../..../####"), ('+', "..../.#../###./.#../...."), ('\\', "#.../.#../.#../..#./..#."), ('/', "...#/..#./..#./.#../.#.."),
    ('[', ".##./.#../.#../.#../.##."), (']', ".##./..#./..#./..#./.##."), ('^', ".#../#.#./..../..../...."), ('&', ".#../#.#./.#../#.#./.#.#"),
    ('%', "#..#/...#/.##./#.../#..#"), ('=', "..../####/..../####/...."), ('$', ".###/##../.##./..##/###."), ('#', ".#.#/####/.#.#/####/.#.#"),
    ('?', ".##./...#/..#./..../..#."), ('*', "..../#.#./.#../#.#./...."), ('"', "#.#./#.#./..../..../...."), ('@', ".##./#..#/#.##/#.../.###"),
    ('\u{c5}', ".#../..../.##./#..#/####/#..#"), ('\u{d6}', "#.#./.##./#..#/#..#/#..#/.##."), ('\u{c4}', "#.#./.##./#..#/####/#..#/#..#"),
];

/// A character's rows as four bits each (the leftmost is 8); letters in either case, anything unknown is blank.
fn glyph_rows(ch: char) -> [u8; 6] {
    let up = ch.to_uppercase().next().unwrap_or(ch);
    let mut out = [0u8; 6];
    if let Some((_, rows)) = FONT.iter().find(|(c, _)| *c == up) {
        for (i, row) in rows.split('/').take(6).enumerate() {
            out[i] = row.chars().take(4).enumerate().fold(0, |b, (k, c)| if c == '#' { b | (8 >> k) } else { b });
        }
    }
    out
}

/// Where a character is in text.bmp, as a column and row of 5 by 6 cells.
pub fn text_cell(ch: char) -> (usize, usize) {
    let c = ch.to_uppercase().next().unwrap_or(ch);
    if c.is_ascii_uppercase() {
        return (c as usize - 'A' as usize, 0);
    }
    const ROW1: &str = "0123456789\u{2026}.:()-'!_+\\/[]^&%.=$#";
    const ROW2: &str = "\u{c5}\u{d6}\u{c4}?*";
    match c {
        '"' => (26, 0),
        '@' => (27, 0),
        ' ' => (29, 0),
        _ => ROW1.chars().position(|r| r == c).map(|i| (i, 1)).or_else(|| ROW2.chars().position(|r| r == c).map(|i| (i, 2))).unwrap_or((3, 2)),
    }
}

/// How wide text is in the small font (5 a letter, the last one without its gap).
pub fn text_width(text: &str) -> i32 {
    (5 * text.chars().count() as i32 - 1).max(0)
}

/// How wide text is in the condensed font.
pub fn micro_width(text: &str) -> i32 {
    (4 * text.chars().count() as i32 - 1).max(0)
}

/// The condensed font's letters (only the ones the mono and stereo signs need), three bits a row.
fn micro_rows(ch: char) -> [u8; 5] {
    let rows = match ch {
        'S' => "###/#../###/..#/###",
        'T' => "###/.#./.#./.#./.#.",
        'E' => "###/#../##./#../###",
        'R' => "##./#.#/##./#.#/#.#",
        'O' => "###/#.#/#.#/#.#/###",
        'M' => "#.#/###/###/#.#/#.#",
        'N' => "##./#.#/#.#/#.#/#.#",
        _ => "",
    };
    let mut out = [0u8; 5];
    for (i, row) in rows.split('/').take(5).enumerate() {
        out[i] = row.chars().take(3).enumerate().fold(0, |b, (k, c)| if c == '#' { b | (4 >> k) } else { b });
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Sheets and sprites

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sheet {
    Main,
    CButtons,
    TitleBar,
    Numbers,
    Text,
    PosBar,
    Volume,
    Balance,
    MonoStereo,
    PlayPaus,
    ShufRep,
    EqMain,
    PlEdit,
}

impl Sheet {
    pub const ALL: [Sheet; 13] = [Sheet::Main, Sheet::CButtons, Sheet::TitleBar, Sheet::Numbers, Sheet::Text, Sheet::PosBar, Sheet::Volume, Sheet::Balance, Sheet::MonoStereo, Sheet::PlayPaus, Sheet::ShufRep, Sheet::EqMain, Sheet::PlEdit];

    /// The file name inside a classic skin.
    pub fn file(self) -> &'static str {
        match self {
            Sheet::Main => "main.bmp",
            Sheet::CButtons => "cbuttons.bmp",
            Sheet::TitleBar => "titlebar.bmp",
            Sheet::Numbers => "numbers.bmp",
            Sheet::Text => "text.bmp",
            Sheet::PosBar => "posbar.bmp",
            Sheet::Volume => "volume.bmp",
            Sheet::Balance => "balance.bmp",
            Sheet::MonoStereo => "monoster.bmp",
            Sheet::PlayPaus => "playpaus.bmp",
            Sheet::ShufRep => "shufrep.bmp",
            Sheet::EqMain => "eqmain.bmp",
            Sheet::PlEdit => "pledit.bmp",
        }
    }
}

/// A part of a sheet: where it is and how big.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub sheet: Sheet,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

pub const fn sp(sheet: Sheet, x: u16, y: u16, w: u16, h: u16) -> Sprite {
    Sprite { sheet, x, y, w, h }
}

use Sheet::{Balance, CButtons, EqMain, Main, MonoStereo, Numbers, PlEdit, PlayPaus, PosBar, ShufRep, Text, TitleBar, Volume};

pub const MAIN_BG: Sprite = sp(Main, 0, 0, 275, 116);
pub const TITLE_ON: Sprite = sp(TitleBar, 27, 0, 275, 14);
pub const TITLE_OFF: Sprite = sp(TitleBar, 27, 15, 275, 14);
pub const SHADE_ON: Sprite = sp(TitleBar, 27, 29, 275, 14);
pub const SHADE_OFF: Sprite = sp(TitleBar, 27, 42, 275, 14);
pub const BTN_MENU: Sprite = sp(TitleBar, 0, 0, 9, 9);
pub const BTN_MINIMISE: Sprite = sp(TitleBar, 9, 0, 9, 9);
pub const BTN_SHADE: Sprite = sp(TitleBar, 0, 18, 9, 9);
pub const BTN_CLOSE: Sprite = sp(TitleBar, 18, 0, 9, 9);
/// A title bar button's pressed picture is nine below its resting one (the shade one's is nine to the right).
pub fn pressed(s: Sprite) -> Sprite {
    if s == BTN_SHADE { sp(TitleBar, 9, 18, 9, 9) } else { Sprite { y: s.y + 9, ..s } }
}
/// Previous, play, pause, stop, next: 23 by 18 each along the top, pressed ones 18 below.
pub fn cbutton(i: u16, down: bool) -> Sprite {
    sp(CButtons, 23 * i, if down { 18 } else { 0 }, 23, 18)
}
pub fn eject(down: bool) -> Sprite {
    sp(CButtons, 114, if down { 16 } else { 0 }, 22, 16)
}
pub fn digit(n: u16) -> Sprite {
    sp(Numbers, 9 * n, 0, 9, 13)
}
pub const MINUS: Sprite = sp(Numbers, 20, 6, 5, 1);
pub const NO_MINUS: Sprite = sp(Numbers, 9, 6, 5, 1);
pub fn glyph_sprite(ch: char) -> Sprite {
    let (c, r) = text_cell(ch);
    sp(Text, 5 * c as u16, 6 * r as u16, 5, 6)
}
pub const POS_BG: Sprite = sp(PosBar, 0, 0, 248, 10);
pub const POS_THUMB: Sprite = sp(PosBar, 248, 0, 29, 10);
pub const POS_THUMB_DOWN: Sprite = sp(PosBar, 278, 0, 29, 10);
/// Volume and balance: 28 pictures, 15 apart; the balance ones are 38 wide, 9 in.
pub fn volume_bg(frame: u16) -> Sprite {
    sp(Volume, 0, 15 * frame.min(27), 68, 13)
}
pub fn balance_bg(frame: u16) -> Sprite {
    sp(Balance, 9, 15 * frame.min(27), 38, 13)
}
pub fn slider_thumb(sheet: Sheet, down: bool) -> Sprite {
    sp(sheet, if down { 0 } else { 15 }, 422, 14, 11)
}
pub fn stereo(lit: bool) -> Sprite {
    sp(MonoStereo, 0, if lit { 0 } else { 12 }, 29, 12)
}
pub fn mono(lit: bool) -> Sprite {
    sp(MonoStereo, 29, if lit { 0 } else { 12 }, 27, 12)
}
pub const IND_PLAY: Sprite = sp(PlayPaus, 0, 0, 9, 9);
pub const IND_PAUSE: Sprite = sp(PlayPaus, 9, 0, 9, 9);
pub const IND_STOP: Sprite = sp(PlayPaus, 18, 0, 9, 9);
pub fn shuffle(on: bool, down: bool) -> Sprite {
    sp(ShufRep, 28, 30 * u16::from(on) + 15 * u16::from(down), 47, 15)
}
pub fn repeat(on: bool, down: bool) -> Sprite {
    sp(ShufRep, 0, 30 * u16::from(on) + 15 * u16::from(down), 28, 15)
}
/// The EQ button (`which` 0) and the PL button (1), lit or not, held down or not.
pub fn toggle(which: u16, on: bool, down: bool) -> Sprite {
    sp(ShufRep, 23 * which + 46 * u16::from(down), 61 + 12 * u16::from(on), 23, 12)
}
pub const EQ_BG: Sprite = sp(EqMain, 0, 0, 275, 116);
pub const EQ_TITLE_ON: Sprite = sp(EqMain, 0, 134, 275, 14);
pub const EQ_TITLE_OFF: Sprite = sp(EqMain, 0, 149, 275, 14);
/// One of the slider backgrounds, 28 of them in two rows of 14.
pub fn eq_slider(frame: u16) -> Sprite {
    let f = frame.min(27);
    sp(EqMain, 13 + 15 * (f % 14), 164 + 65 * (f / 14), 14, 63)
}
pub fn eq_thumb(down: bool) -> Sprite {
    sp(EqMain, 0, if down { 176 } else { 164 }, 11, 11)
}
pub fn eq_on(on: bool, down: bool) -> Sprite {
    sp(EqMain, 10 + 59 * u16::from(on) + 118 * u16::from(down), 119, 26, 12)
}
pub fn eq_auto(on: bool, down: bool) -> Sprite {
    sp(EqMain, 36 + 59 * u16::from(on) + 118 * u16::from(down), 119, 32, 12)
}
pub fn eq_presets(down: bool) -> Sprite {
    sp(EqMain, 224, if down { 176 } else { 164 }, 44, 12)
}
pub const EQ_GRAPH: Sprite = sp(EqMain, 0, 294, 113, 19);
pub const EQ_PREAMP_LINE: Sprite = sp(EqMain, 0, 314, 113, 1);
pub const PL_CORNER_L: Sprite = sp(PlEdit, 0, 21, 25, 20);
pub const PL_TITLE: Sprite = sp(PlEdit, 26, 21, 100, 20);
pub const PL_TOP_TILE: Sprite = sp(PlEdit, 127, 21, 25, 20);
pub const PL_CORNER_R: Sprite = sp(PlEdit, 153, 21, 25, 20);
pub const PL_LEFT: Sprite = sp(PlEdit, 0, 42, 12, 29);
pub const PL_RIGHT: Sprite = sp(PlEdit, 31, 42, 20, 29);
pub const PL_BOTTOM_L: Sprite = sp(PlEdit, 0, 72, 125, 38);
pub const PL_BOTTOM_TILE: Sprite = sp(PlEdit, 179, 0, 25, 38);
pub const PL_BOTTOM_R: Sprite = sp(PlEdit, 126, 72, 150, 38);
pub const PL_SCROLL: Sprite = sp(PlEdit, 52, 53, 8, 18);
pub const PL_SCROLL_DOWN: Sprite = sp(PlEdit, 61, 53, 8, 18);
/// The same with the window not in front: the top pieces 21 higher in the sheet's first rows.
pub fn pl_top(s: Sprite, active: bool) -> Sprite {
    if active { Sprite { y: 0, ..s } } else { s }
}
pub const PL_SHADE_L: Sprite = sp(PlEdit, 72, 42, 25, 14);
pub const PL_SHADE_TILE: Sprite = sp(PlEdit, 72, 57, 25, 14);
pub const PL_SHADE_R: Sprite = sp(PlEdit, 99, 57, 50, 14);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlColours {
    pub normal: Rgb,
    pub current: Rgb,
    pub normal_bg: Rgb,
    pub selected_bg: Rgb,
}

#[derive(Clone, Debug)]
pub struct Skin {
    pub name: String,
    pub sheets: HashMap<Sheet, Image>,
    /// The 24 colours of the visualiser: background, the dots, the 16 of the analyser from top to bottom, the 5 of
    /// the scope, and the peak mark.
    pub vis: [Rgb; 24],
    pub pl: PlColours,
    /// Which sheets came from a classic skin (the others are LimAmp's own).
    pub from_skin: Vec<Sheet>,
}

/// The colours LimAmp's own skin is drawn in. Every palette is drawn the same way, only the colours change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub body: Rgb,
    pub body_hi: Rgb,
    pub body_lo: Rgb,
    /// The dark glass of the displays, which stays dark in a light palette as a hardware display would.
    pub well: Rgb,
    // The lit parts of the displays and the lemon mark.
    pub lemon: Rgb,
    pub lemon_dk: Rgb,
    pub lemon_lt: Rgb,
    pub leaf: Rgb,
    pub led_off: Rgb,
    /// Text on the displays, and text on the body.
    pub ink: Rgb,
    pub label: Rgb,
    /// The player's name under the lemon.
    pub mark: Rgb,
    // Controls on the body.
    pub accent: Rgb,
    pub accent_dk: Rgb,
    pub glyph: Rgb,
    pub glyph_down: Rgb,
    pub off_ink: Rgb,
    pub btn_up_top: Rgb,
    pub btn_up_bot: Rgb,
    pub btn_dn_top: Rgb,
    pub btn_dn_bot: Rgb,
    pub title_on_top: Rgb,
    pub title_on_bot: Rgb,
    pub title_off_top: Rgb,
    pub title_off_bot: Rgb,
    pub ridge_on: Rgb,
    pub ridge_off: Rgb,
    pub title_ink_on: Rgb,
    pub title_ink_off: Rgb,
    pub shade_ink_off: Rgb,
    pub strip_top: Rgb,
    pub mono_on_bg: Rgb,
    pub mono_off_bg: Rgb,
    pub mono_off_ink: Rgb,
    pub stop: Rgb,
    pub rpt_up: Rgb,
    pub rpt_dn: Rgb,
    pub groove_off: Rgb,
    pub eq_bg: Rgb,
    pub eq_groove: Rgb,
    pub pre_line: Rgb,
    pub pl_end: Rgb,
    // The visualiser, and the playlist's text.
    pub vis_bg: Rgb,
    pub vis_dots: Rgb,
    /// The analyser's ramp from its top to its bottom: three colours it runs through.
    pub vis_ramp: [Rgb; 3],
    pub pl: PlColours,
    /// What is lit on the displays: the digits, the play mark, the level fills, from dim to bright. Lemon on dark
    /// glass; a light palette's displays are tinted paper with dark ink instead.
    pub lit: Rgb,
    pub lit_dk: Rgb,
    pub lit_lt: Rgb,
    /// The sliders' fill from its start to its end, and the graph's line from the top to the bottom.
    pub fill: [Rgb; 2],
    pub line: [Rgb; 3],
    /// The position bar's thumb (resting, pressed, its centre), and the equaliser sliders' centre ticks.
    pub thumb: [Rgb; 3],
    pub tick: Rgb,
}

/// What a window theme gives the palettes: the colours of Limoniter's own light or dark window theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColours {
    pub light: bool,
    pub window: Rgb,
    pub ribbon: Rgb,
    pub hover: Rgb,
    pub selected: Rgb,
    pub field: Rgb,
    pub text: Rgb,
    pub text_faint: Rgb,
    pub accent: Rgb,
}

const LEMON: Rgb = [244, 213, 60];
const LEMON_DK: Rgb = [150, 124, 16];
const LEMON_LT: Rgb = [255, 246, 170];
const LEAF: Rgb = [104, 174, 58];
const DEEP_LEAF: Rgb = [58, 118, 52];
const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];

fn luma(c: Rgb) -> f32 {
    0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2])
}

/// What the readable palettes are held to: contrast ratios as WCAG counts them, and how much lighter and darker
/// than the body (in 0 to 255 of brightness) the bevels are. The body is kept far enough from white and black for
/// both bevels to have room.
const TEXT_CONTRAST: f32 = 4.5;
const GLYPH_CONTRAST: f32 = 3.0;
const LIT_CONTRAST: f32 = 3.0;
const BEVEL_LUMA: f32 = 12.0;
const BODY_LUMA: (f32, f32) = (14.0, 241.0);

/// A colour as hue, saturation and lightness (each 0 to 1, the hue in turns).
fn to_hsl(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let l = (hi + lo) / 2.0;
    if hi == lo {
        return [0.0, 0.0, l];
    }
    let d = hi - lo;
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, s, l]
}

fn from_hsl([h, s, l]: [f32; 3]) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0).floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The colour with its lightness moved a fraction `t` of the way to white (`up`) or to black, hue and saturation kept.
fn shifted(c: Rgb, t: f32, up: bool) -> Rgb {
    let [h, s, l] = to_hsl(c);
    from_hsl([h, s, if up { l + (1.0 - l) * t } else { l - l * t }])
}

/// The first colour on the way from `c` towards white or black (in a hundred steps) that `ok` accepts.
fn first_shift(c: Rgb, up: bool, ok: impl Fn(Rgb) -> bool) -> Option<Rgb> {
    (1..=100).map(|i| shifted(c, i as f32 / 100.0, up)).find(|n| ok(*n))
}

/// `fg` as it is if it reaches `ratio` of contrast against `bg`, else the nearest lightness of the same hue that
/// does, moving away from `bg` first (and the other way only when that can't reach it).
fn readable(fg: Rgb, bg: Rgb, ratio: f32) -> Rgb {
    let enough = |c: Rgb| crate::picture_theme::contrast(c, bg) >= ratio;
    if enough(fg) {
        return fg;
    }
    let bg_is_light = crate::picture_theme::luminance(bg) > 0.18;
    first_shift(fg, !bg_is_light, enough).or_else(|| first_shift(fg, bg_is_light, enough)).unwrap_or(if bg_is_light { BLACK } else { WHITE })
}

/// A bevel colour at least `gap` of brightness lighter (`up`) or darker than the body, by moving its lightness.
fn apart(edge: Rgb, body: Rgb, gap: f32, up: bool) -> Rgb {
    let enough = |c: Rgb| if up { luma(c) - luma(body) >= gap } else { luma(body) - luma(c) >= gap };
    if enough(edge) { edge } else { first_shift(edge, up, enough).unwrap_or(if up { WHITE } else { BLACK }) }
}

/// A colour whose brightness is within `lo` to `hi`, moving its lightness only if it is outside them.
fn keep_luma(c: Rgb, lo: f32, hi: f32) -> Rgb {
    let l = luma(c);
    if l < lo {
        first_shift(c, true, |n| luma(n) >= lo).unwrap_or(c)
    } else if l > hi {
        first_shift(c, false, |n| luma(n) <= hi).unwrap_or(c)
    } else {
        c
    }
}

impl Palette {
    /// LimAmp Grey: the first own skin, in its green-grey and lemon.
    pub fn grey() -> Palette {
        Palette {
            body: [38, 43, 36],
            body_hi: [78, 86, 66],
            body_lo: [14, 17, 13],
            well: [8, 12, 8],
            lemon: LEMON,
            lemon_dk: LEMON_DK,
            lemon_lt: LEMON_LT,
            leaf: LEAF,
            led_off: [60, 58, 24],
            ink: [214, 220, 190],
            label: [214, 220, 190],
            mark: LEMON_DK,
            accent: LEMON,
            accent_dk: LEMON_DK,
            glyph: LEMON_LT,
            glyph_down: LEMON,
            off_ink: [150, 156, 130],
            btn_up_top: [70, 78, 60],
            btn_up_bot: [40, 46, 34],
            btn_dn_top: [46, 52, 40],
            btn_dn_bot: [30, 35, 28],
            title_on_top: [74, 82, 52],
            title_on_bot: [34, 40, 26],
            title_off_top: [48, 52, 42],
            title_off_bot: [30, 33, 27],
            ridge_on: LEMON_DK,
            ridge_off: [14, 17, 13],
            title_ink_on: LEMON,
            title_ink_off: [120, 118, 80],
            shade_ink_off: [140, 140, 110],
            strip_top: [60, 66, 46],
            mono_on_bg: [40, 46, 30],
            mono_off_bg: [20, 24, 18],
            mono_off_ink: [70, 74, 54],
            stop: [60, 40, 20],
            rpt_up: [50, 56, 42],
            rpt_dn: [30, 35, 28],
            groove_off: [28, 34, 26],
            eq_bg: [18, 22, 16],
            eq_groove: [30, 36, 28],
            pre_line: [90, 96, 70],
            pl_end: [28, 32, 26],
            vis_bg: [6, 9, 6],
            vis_dots: [24, 30, 22],
            vis_ramp: [LEMON, LEAF, [30, 90, 40]],
            pl: PlColours { normal: [196, 210, 170], current: LEMON_LT, normal_bg: [10, 14, 10], selected_bg: [58, 74, 34] },
            lit: LEMON,
            lit_dk: LEMON_DK,
            lit_lt: LEMON_LT,
            fill: [LEAF, LEMON],
            line: [LEMON_LT, LEMON, LEAF],
            thumb: [LEMON_DK, LEMON, LEMON_LT],
            tick: [78, 86, 66],
        }
    }

    /// LimAmp Light or Dark, or the skin that matches any window theme, from that theme's colours: the same bevels
    /// (light at the top left, dark at the bottom right), the displays dark glass in both, the controls in the
    /// theme's accent where it shows. A theme made from a photo can have colours Limoniter's own never have, so what
    /// has to be readable is held to it: the text against the body and the playlist's, the displays' lit parts
    /// against their glass, and the bevels against the body. Only a colour's lightness is moved, never its hue, and
    /// only where it falls short, so a theme that was already readable comes out exactly as it is.
    pub fn from_theme(t: &ThemeColours) -> Palette {
        let t = &ThemeColours { window: keep_luma(t.window, BODY_LUMA.0, BODY_LUMA.1), ribbon: keep_luma(t.ribbon, BODY_LUMA.0, BODY_LUMA.1), ..*t };
        let mut p = Palette::from_theme_drawn(t);
        p.label = readable(p.label, p.body, TEXT_CONTRAST);
        p.ink = readable(p.ink, p.well, TEXT_CONTRAST);
        p.glyph = readable(p.glyph, p.btn_up_bot, GLYPH_CONTRAST);
        p.lit = readable(p.lit, p.well, LIT_CONTRAST);
        p.lit_lt = readable(p.lit_lt, p.well, LIT_CONTRAST);
        p.pl.normal = readable(p.pl.normal, p.pl.normal_bg, TEXT_CONTRAST);
        p.pl.current = readable(p.pl.current, p.pl.normal_bg, TEXT_CONTRAST);
        p.pl.selected_bg = readable(p.pl.selected_bg, p.pl.normal, TEXT_CONTRAST);
        p
    }

    fn from_theme_drawn(t: &ThemeColours) -> Palette {
        let light = t.light;
        let body = if light { mix(t.window, t.ribbon, 0.5) } else { t.ribbon };
        let body_hi = if light { mix(body, WHITE, 0.7) } else { mix(body, WHITE, 0.2) };
        let body_lo = if light { mix(body, t.text, 0.4) } else { mix(body, BLACK, 0.55) };
        // Light at the top left and dark at the bottom right must show, even on a body nearly as light or dark as
        // they can go, or with a text colour close to the body's.
        let body_hi = apart(body_hi, body, BEVEL_LUMA, true);
        let body_lo = apart(body_lo, body, BEVEL_LUMA, false);
        // Light: displays are tinted paper with dark ink, framed by the bevel; dark: dark glass.
        let well = if light { mix(t.field, t.accent, 0.08) } else { mix(t.field, BLACK, 0.4) };
        let lit = mix(t.text, t.accent, 0.35);
        // The theme's accent, unless it hardly stands out from the body: then the lemon.
        let accent = if (luma(t.accent) - luma(body)).abs() < 40.0 { if light { LEMON_DK } else { LEMON } } else { t.accent };
        let accent_dk = mix(accent, body_lo, 0.45);
        let accent_lt = mix(accent, WHITE, 0.45);
        let ink = t.text;
        let glyph = if light { t.text } else { accent_lt };
        let title_on_top = mix(body, accent, if light { 0.5 } else { 0.4 });
        let title_on_bot = mix(body, accent, if light { 0.2 } else { 0.1 });
        let title_off_top = mix(body, t.text, 0.08);
        let title_off_bot = mix(body, body_lo, 0.25);
        let btn_up_top = mix(body, body_hi, 0.75);
        let btn_up_bot = mix(body, body_lo, 0.15);
        let btn_dn_top = mix(body, body_lo, 0.2);
        let btn_dn_bot = mix(body, body_lo, 0.45);
        let ramp = if light { [accent, mix(accent, DEEP_LEAF, 0.45), DEEP_LEAF] } else { [LEMON, accent, mix(accent, t.window, 0.55)] };
        Palette {
            body,
            body_hi,
            body_lo,
            well,
            lemon: LEMON,
            lemon_dk: LEMON_DK,
            lemon_lt: LEMON_LT,
            leaf: LEAF,
            led_off: if light { mix(well, t.text, 0.09) } else { mix(well, LEMON, 0.2) },
            ink,
            label: t.text,
            mark: if light { accent_dk } else { accent },
            accent,
            accent_dk,
            glyph,
            glyph_down: accent,
            off_ink: mix(body, t.text, 0.7),
            btn_up_top,
            btn_up_bot,
            btn_dn_top,
            btn_dn_bot,
            title_on_top,
            title_on_bot,
            title_off_top,
            title_off_bot,
            ridge_on: accent_dk,
            ridge_off: body_lo,
            title_ink_on: if light { BLACK } else { accent_lt },
            title_ink_off: t.text_faint,
            shade_ink_off: t.text_faint,
            strip_top: mix(title_on_bot, body_hi, 0.5),
            mono_on_bg: if light { mix(well, accent, 0.18) } else { mix(well, accent, 0.25) },
            mono_off_bg: well,
            mono_off_ink: mix(well, ink, if light { 0.4 } else { 0.35 }),
            stop: [60, 40, 20],
            rpt_up: mix(body, body_hi, 0.35),
            rpt_dn: mix(body, body_lo, 0.3),
            groove_off: mix(well, ink, if light { 0.2 } else { 0.1 }),
            eq_bg: if light { mix(well, body, 0.4) } else { mix(well, BLACK, 0.4) },
            eq_groove: mix(well, ink, if light { 0.3 } else { 0.13 }),
            pre_line: mix(well, ink, if light { 0.5 } else { 0.45 }),
            pl_end: mix(body, body_lo, 0.35),
            vis_bg: if light { mix(well, ink, 0.05) } else { mix(well, BLACK, 0.4) },
            vis_dots: mix(well, ink, if light { 0.13 } else { 0.18 }),
            vis_ramp: ramp,
            pl: PlColours { normal: t.text, current: if light { mix(accent, BLACK, 0.3) } else { accent_lt }, normal_bg: t.field, selected_bg: t.selected },
            lit: if light { lit } else { LEMON },
            lit_dk: if light { mix(well, t.text, 0.55) } else { LEMON_DK },
            lit_lt: if light { accent } else { LEMON_LT },
            fill: if light { [accent_dk, accent] } else { [LEAF, LEMON] },
            line: if light { [accent, mix(accent, DEEP_LEAF, 0.5), DEEP_LEAF] } else { [LEMON_LT, LEMON, LEAF] },
            thumb: if light { [accent_dk, accent, accent_lt] } else { [LEMON_DK, LEMON, LEMON_LT] },
            tick: if light { mix(well, t.text, 0.5) } else { body_hi },
        }
    }
}

impl Skin {
    /// LimAmp Grey, the skin LimAmp first had.
    pub fn own() -> Skin {
        Skin::drawn("LimAmp Grey", &Palette::grey())
    }

    /// An own skin of a palette: every sheet drawn the same way in its colours.
    pub fn drawn(name: &str, p: &Palette) -> Skin {
        let mut sheets = HashMap::new();
        for s in Sheet::ALL {
            sheets.insert(s, draw_sheet(s, p));
        }
        let mut vis = [[0u8; 3]; 24];
        vis[0] = p.vis_bg;
        vis[1] = p.vis_dots;
        let [top, mid, bottom] = p.vis_ramp;
        for i in 0..16 {
            let t = i as f32 / 15.0;
            // From the top colour through the middle one to the bottom one.
            vis[2 + i] = if t < 0.5 { mix(top, mid, t * 2.0) } else { mix(mid, bottom, (t - 0.5) * 2.0) };
        }
        for i in 0..5 {
            vis[18 + i] = mix(p.lit_lt, p.lit, i as f32 / 4.0);
        }
        vis[23] = p.lit_lt;
        Skin { name: name.into(), sheets, vis, pl: p.pl, from_skin: Vec::new() }
    }

    #[cfg(test)]
    pub fn is_classic(&self) -> bool {
        !self.from_skin.is_empty()
    }

    /// A classic skin (the bytes of a `.wsz`, a zip), the parts it lacks from LimAmp's own.
    pub fn from_wsz(bytes: Vec<u8>, name: &str) -> Result<Skin, String> {
        let zip = crate::media::zip::Zip::open(Arc::new(bytes))?;
        let names = zip.file_names();
        let find = |wanted: &str| names.iter().find(|n| n.rsplit(['/', '\\']).next().is_some_and(|b| b.eq_ignore_ascii_case(wanted))).cloned();
        let mut skin = Skin::own();
        skin.name = name.to_string();
        for sheet in Sheet::ALL {
            let alt = if sheet == Sheet::Numbers { find("numbers.bmp").or_else(|| find("nums_ex.bmp")) } else { find(sheet.file()) };
            if let Some(path) = alt
                && let Some(Ok(data)) = zip.read_path(&path)
                && let Ok(image) = decode_bmp(&data)
            {
                skin.sheets.insert(sheet, image);
                skin.from_skin.push(sheet);
            }
        }
        if skin.from_skin.is_empty() {
            return Err(crate::i18n::tr("That archive has none of a classic skin's pictures.").into());
        }
        if let Some(Ok(data)) = find("viscolor.txt").and_then(|p| zip.read_path(&p)) {
            let text = String::from_utf8_lossy(&data);
            for (i, line) in text.lines().take(24).enumerate() {
                let n: Vec<u8> = line.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).take(3).filter_map(|s| s.parse::<u32>().ok()).map(|v| v.min(255) as u8).collect();
                if n.len() == 3 {
                    skin.vis[i] = [n[0], n[1], n[2]];
                }
            }
        }
        if let Some(Ok(data)) = find("pledit.txt").and_then(|p| zip.read_path(&p)) {
            let text = String::from_utf8_lossy(&data);
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=')
                    && let Some(c) = parse_hex(v)
                {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "normal" => skin.pl.normal = c,
                        "current" => skin.pl.current = c,
                        "normalbg" => skin.pl.normal_bg = c,
                        "selectedbg" => skin.pl.selected_bg = c,
                        _ => {}
                    }
                }
            }
        }
        Ok(skin)
    }

    /// Whether the sheet is big enough to hold the sprite (a damaged skin isn't read past its edge).
    pub fn has(&self, s: Sprite) -> bool {
        self.sheets.get(&s.sheet).is_some_and(|i| usize::from(s.x + s.w) <= i.w && usize::from(s.y + s.h) <= i.h)
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|k| (f32::from(a[k]) * (1.0 - t) + f32::from(b[k]) * t).round() as u8)
}

fn parse_hex(v: &str) -> Option<Rgb> {
    let h = v.trim().trim_start_matches('#');
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(|n| [(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

// ---------------------------------------------------------------------------------------------------------------
// BMP

/// Reads a Windows bitmap: 1, 4, 8, 24 or 32 bits, not compressed.
pub fn decode_bmp(b: &[u8]) -> Result<Image, String> {
    let bad = || crate::i18n::tr("That picture isn't a bitmap LimAmp can read.").to_string();
    let u16at = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let u32at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    if b.get(..2) != Some(b"BM") {
        return Err(bad());
    }
    let data = u32at(10).ok_or_else(bad)? as usize;
    let head = u32at(14).ok_or_else(bad)? as usize;
    let (w, h, bits, compression, colours) = if head == 12 {
        (i32::from(u16at(18).ok_or_else(bad)?), i32::from(u16at(20).ok_or_else(bad)?), u16at(24).ok_or_else(bad)?, 0, 0)
    } else {
        (u32at(18).ok_or_else(bad)? as i32, u32at(22).ok_or_else(bad)? as i32, u16at(28).ok_or_else(bad)?, u32at(30).ok_or_else(bad)?, u32at(46).ok_or_else(bad)? as usize)
    };
    let (top_down, h) = (h < 0, h.unsigned_abs() as usize);
    if w <= 0 || w > 4096 || h == 0 || h > 4096 || !matches!(bits, 1 | 4 | 8 | 24 | 32) || !matches!(compression, 0 | 3) {
        return Err(bad());
    }
    let w = w as usize;
    let entry = if head == 12 { 3 } else { 4 };
    let palette_len = if bits <= 8 { if colours == 0 { 1 << bits } else { colours.min(1 << bits) } } else { 0 };
    let palette: Vec<Rgb> = (0..palette_len).map(|i| { let at = 14 + head + i * entry; [*b.get(at + 2).unwrap_or(&0), *b.get(at + 1).unwrap_or(&0), *b.get(at).unwrap_or(&0)] }).collect();
    let stride = (w * usize::from(bits)).div_ceil(32) * 4;
    let mut image = Image::new(w, h);
    for y in 0..h {
        let row = data + stride * y;
        let dest = if top_down { y } else { h - 1 - y };
        let line = b.get(row..row + stride).ok_or_else(bad)?;
        for x in 0..w {
            let c: Rgb = match bits {
                24 => [line[x * 3 + 2], line[x * 3 + 1], line[x * 3]],
                32 => [line[x * 4 + 2], line[x * 4 + 1], line[x * 4]],
                8 => *palette.get(usize::from(line[x])).unwrap_or(&[0; 3]),
                4 => *palette.get(usize::from(line[x / 2] >> (if x % 2 == 0 { 4 } else { 0 }) & 15)).unwrap_or(&[0; 3]),
                _ => *palette.get(usize::from(line[x / 8] >> (7 - x % 8) & 1)).unwrap_or(&[0; 3]),
            };
            image.px[dest * w + x] = rgba(c);
        }
    }
    Ok(image)
}

/// A 24-bit bitmap of the picture (for the tests' skins).
#[cfg(test)]
pub fn encode_bmp(image: &Image) -> Vec<u8> {
    let stride = (image.w * 3).div_ceil(4) * 4;
    let size = 54 + stride * image.h;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(image.w as u32).to_le_bytes());
    out.extend_from_slice(&(image.h as u32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for y in (0..image.h).rev() {
        let start = out.len();
        for x in 0..image.w {
            let p = image.px[y * image.w + x];
            out.extend_from_slice(&[p[2], p[1], p[0]]);
        }
        out.resize(start + stride, 0);
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// LimAmp's own skin, drawn

pub(crate) fn draw_sheet(sheet: Sheet, p: &Palette) -> Image {
    match sheet {
        Sheet::Main => draw_main(p),
        Sheet::CButtons => draw_cbuttons(p),
        Sheet::TitleBar => draw_titlebar(p),
        Sheet::Numbers => draw_numbers(p),
        Sheet::Text => draw_text_sheet(p),
        Sheet::PosBar => draw_posbar(p),
        Sheet::Volume => draw_slider(p, 68, 28, false),
        Sheet::Balance => draw_slider(p, 68, 28, true),
        Sheet::MonoStereo => draw_monoster(p),
        Sheet::PlayPaus => draw_playpaus(p),
        Sheet::ShufRep => draw_shufrep(p),
        Sheet::EqMain => draw_eqmain(p),
        Sheet::PlEdit => draw_pledit(p),
    }
}

fn panel(im: &mut Image, p: &Palette, x: i32, y: i32, w: i32, h: i32) {
    im.rect(x, y, w, h, p.body);
    im.bevel(x, y, w, h, p.body_hi, p.body_lo);
}

fn well(im: &mut Image, p: &Palette, x: i32, y: i32, w: i32, h: i32) {
    im.rect(x, y, w, h, p.well);
    im.bevel(x - 1, y - 1, w + 2, h + 2, p.body_lo, p.body_hi);
}

/// A lemon: an oval with a point at each end, a highlight and a leaf. LimAmp's mark, in the corner of the main window.
fn lemon(im: &mut Image, p: &Palette, x: i32, y: i32) {
    for yy in 0..13 {
        for xx in 0..15 {
            let (dx, dy) = ((xx as f32 - 7.0) / 7.2, (yy as f32 - 6.0) / 5.4);
            let r = dx * dx + dy * dy;
            // The points of the ends.
            let tip = (dx.abs() > 0.8 && dy.abs() < 0.2) as i32 as f32 * 0.3;
            if r < 1.0 + tip {
                let c = if dx < -0.2 && dy < -0.1 { p.lemon_lt } else if r > 0.7 { p.lemon_dk } else { p.lemon };
                im.set(x + xx, y + yy, c);
            }
        }
    }
    im.rect(x + 8, y - 3, 3, 2, p.leaf);
    im.set(x + 7, y - 2, p.leaf);
    im.set(x + 11, y - 4, p.leaf);
}

fn draw_main(p: &Palette) -> Image {
    let mut im = Image::new(275, 116);
    panel(&mut im, p, 0, 0, 275, 116);
    // The body's fine lines.
    im.rect(2, 14, 271, 1, p.body_lo);
    well(&mut im, p, 11, 21, 98, 46);
    well(&mut im, p, 24, 43, 76, 16);
    well(&mut im, p, 110, 22, 156, 9);
    well(&mut im, p, 110, 41, 96, 9);
    // Clutter bar's well with its five letters.
    well(&mut im, p, 11, 21, 9, 44);
    for (i, ch) in "OAIDV".chars().enumerate() {
        im.glyph(13, 24 + 8 * i as i32, ch, p.lit_dk);
    }
    // Where the time goes: dim LED segments under it are drawn by the numbers themselves. The colon between the
    // minutes (their ink ending at 66: the digits are 7 pixels wide in Winamp's 9-pixel cells, at 48 and 60) and the
    // seconds (from 78) is part of the background, two dots in the middle of the gap.
    for y in [29, 34] {
        im.rect(71, y, 2, 2, p.lit);
    }
    im.text(128, 43, "KBPS", p.ink);
    im.text(168, 43, "KHZ", p.ink);
    well(&mut im, p, 211, 40, 58, 14);
    well(&mut im, p, 106, 56, 70, 15);
    well(&mut im, p, 176, 56, 40, 15);
    well(&mut im, p, 15, 71, 250, 12);
    // The lemon mark, and the player's name under it.
    lemon(&mut im, p, 249, 94);
    im.text(242, 108, "LIMAMP", p.mark);
    // Grooves the button rows sit in.
    im.rect(8, 85, 259, 1, p.body_lo);
    im.rect(8, 86, 259, 1, p.body_hi);
    im
}

fn button_face(im: &mut Image, p: &Palette, x: i32, y: i32, w: i32, h: i32, down: bool) {
    let (top, bottom) = if down { (p.btn_dn_top, p.btn_dn_bot) } else { (p.btn_up_top, p.btn_up_bot) };
    im.vgrad(x, y, w, h, top, bottom);
    if down {
        im.bevel(x, y, w, h, p.body_lo, p.body_hi);
    } else {
        im.bevel(x, y, w, h, p.body_hi, p.body_lo);
    }
}

fn draw_cbuttons(p: &Palette) -> Image {
    let mut im = Image::new(136, 36);
    for down in [false, true] {
        let oy = if down { 18 } else { 0 } + i32::from(down);
        let ink = if down { p.glyph_down } else { p.glyph };
        for i in 0..5 {
            let x = 23 * i;
            button_face(&mut im, p, x, oy - i32::from(down), 23, 18, down);
            let (cx, cy) = (x + 11 + i32::from(down), oy + 8);
            match i {
                0 => {
                    im.rect(cx - 5, cy - 3, 2, 7, ink);
                    for k in 0..4 {
                        im.rect(cx - 3 + k, cy - k, 1, 2 * k + 1, ink);
                    }
                }
                1 => (0..5).for_each(|k| im.rect(cx - 3 + k, cy - 4 + k, 1, 9 - 2 * k, ink)),
                2 => {
                    im.rect(cx - 4, cy - 3, 3, 7, ink);
                    im.rect(cx + 1, cy - 3, 3, 7, ink);
                }
                3 => im.rect(cx - 3, cy - 3, 7, 7, ink),
                _ => {
                    im.rect(cx + 3, cy - 3, 2, 7, ink);
                    for k in 0..4 {
                        im.rect(cx - 4 + k, cy - 3 + k, 1, 7 - 2 * k, ink);
                    }
                }
            }
        }
        let ey = if down { 16 } else { 0 };
        button_face(&mut im, p, 114, ey, 22, 16, down);
        let ink = if down { p.glyph_down } else { p.glyph };
        for k in 0..4 {
            im.rect(122 + 3 - k + 1, ey + 3 + k + i32::from(down), 2 * k + 1, 1, ink);
        }
        im.rect(122, ey + 9 + i32::from(down), 9, 2, ink);
    }
    im
}

fn draw_titlebar(p: &Palette) -> Image {
    let mut im = Image::new(344, 87);
    for (y, on) in [(0, true), (15, false)] {
        im.vgrad(27, y, 275, 14, if on { p.title_on_top } else { p.title_off_top }, if on { p.title_on_bot } else { p.title_off_bot });
        im.rect(27, y, 275, 1, p.body_hi);
        // Ridges either side of the name.
        // The sheet's bar starts at x 27 of the window's: the menu button ends at 15 and the others begin at 244. The
        // name's plate is centred on the bar (window 110 to 164), three clear on each side before the ridges.
        for k in 0..3 {
            im.rect(27 + 19, y + 4 + 3 * k, 88, 1, if on { p.ridge_on } else { p.ridge_off });
            im.rect(27 + 168, y + 4 + 3 * k, 72, 1, if on { p.ridge_on } else { p.ridge_off });
        }
        im.rect(27 + 110, y + 2, 55, 10, if on { p.title_on_bot } else { p.title_off_bot });
        // The name and the lemon are one group, centred in the plate.
        let group = text_width("LIMAMP") + 4 + 7;
        let gx = 27 + 110 + (55 - group) / 2;
        im.text(gx, y + 4, "LIMAMP", if on { p.title_ink_on } else { p.title_ink_off });
        lemon_mini(&mut im, p, gx + text_width("LIMAMP") + 4, y + 3);
    }
    for (y, on) in [(29, true), (42, false)] {
        im.vgrad(27, y, 275, 14, if on { p.title_on_top } else { p.title_off_top }, if on { p.title_on_bot } else { p.title_off_bot });
        im.rect(27, y, 275, 1, p.body_hi);
        // The shade-mode controls, drawn small: previous, play, pause, stop, next, eject at x 169, 177, 185, 193, 208, 216.
        let ink = if on { p.glyph } else { p.shade_ink_off };
        let at = |x: i32| 27 + x;
        im.rect(at(169), y + 4, 1, 5, ink);
        for k in 0..3 { im.rect(at(170) + k, y + 6 - k, 1, 1 + 2 * k, ink); }
        for k in 0..4 { im.rect(at(177) + k, y + 3 + k, 1, 7 - 2 * k, ink); }
        im.rect(at(185), y + 4, 2, 5, ink);
        im.rect(at(188), y + 4, 2, 5, ink);
        im.rect(at(193), y + 4, 5, 5, ink);
        im.rect(at(214) - 6, y + 4, 1, 5, ink);
        for k in 0..3 { im.rect(at(208) + k, y + 4 + k, 1, 5 - 2 * k, ink); }
        for k in 0..3 { im.rect(at(216) + 2 - k, y + 4 + k, 2 * k + 1, 1, ink); }
        im.rect(at(216), y + 8, 5, 1, ink);
    }
    // The four little buttons, resting and pressed.
    for (bx, by, kind) in [(0, 0, 0), (9, 0, 1), (18, 0, 2), (0, 18, 3)] {
        for down in [false, true] {
            let y = by + if down && kind != 3 { 9 } else { 0 };
            let x = if kind == 3 && down { 9 } else { bx };
            button_face(&mut im, p, x, y, 9, 9, down);
            let ink = if down { p.glyph_down } else { p.glyph };
            match kind {
                0 => im.rect(x + 2, y + 3, 5, 3, ink),
                1 => im.rect(x + 2, y + 6, 5, 1, ink),
                2 => {
                    for k in 0..5 {
                        im.set(x + 2 + k, y + 2 + k, ink);
                        im.set(x + 6 - k, y + 2 + k, ink);
                    }
                }
                _ => im.rect(x + 2, y + 3, 5, 2, ink),
            }
        }
    }
    // The clutter bar's own pieces (not shown by LimAmp, but a classic skin has them).
    im.rect(304, 0, 8, 43, p.body);
    im
}

fn lemon_mini(im: &mut Image, p: &Palette, x: i32, y: i32) {
    im.rect(x, y + 1, 7, 5, p.lemon);
    im.rect(x + 1, y, 5, 7, p.lemon);
    im.set(x + 1, y + 1, p.lemon_lt);
    im.set(x + 6, y - 1, p.leaf);
}

fn draw_numbers(p: &Palette) -> Image {
    let mut im = Image::new(99, 13);
    // Seven segments: top, upper left, upper right, middle, lower left, lower right, bottom.
    const SEGS: [[bool; 7]; 10] = [
        [true, true, true, false, true, true, true],
        [false, false, true, false, false, true, false],
        [true, false, true, true, true, false, true],
        [true, false, true, true, false, true, true],
        [false, true, true, true, false, true, false],
        [true, true, false, true, false, true, true],
        [true, true, false, true, true, true, true],
        [true, false, true, false, false, true, false],
        [true, true, true, true, true, true, true],
        [true, true, true, true, false, true, true],
    ];
    // Each digit is 7 pixels wide at the left of its 9-pixel cell (Winamp's places put the cells side by side), so
    // there's a gap between digits and room right of the seconds in the display.
    for (n, segs) in SEGS.iter().enumerate() {
        let x = 9 * n as i32;
        let c = |lit: bool| if lit { p.lit } else { p.led_off };
        im.rect(x + 2, 0, 3, 1, c(segs[0]));
        im.rect(x, 1, 2, 5, c(segs[1]));
        im.rect(x + 5, 1, 2, 5, c(segs[2]));
        // Winamp's minus is the 5 pixels from 20 across in the middle row, the middle of the 2: so the 2's reaches
        // its right side.
        im.rect(x + 2, 6, if n == 2 { 5 } else { 3 }, 1, c(segs[3]));
        im.rect(x, 7, 2, 5, c(segs[4]));
        im.rect(x + 5, 7, 2, 5, c(segs[5]));
        im.rect(x + 2, 12, 3, 1, c(segs[6]));
    }
    // Digit 10 is the blank, a dim eight.
    im
}

fn draw_text_sheet(p: &Palette) -> Image {
    let mut im = Image::new(155, 18);
    let rows = ["ABCDEFGHIJKLMNOPQRSTUVWXYZ\"@ ", "0123456789\u{2026}.:()-'!_+\\/[]^&%.=$#", "\u{c5}\u{d6}\u{c4}?*"];
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            // Each in its own cell of the layout.
            im.glyph(5 * c as i32, 6 * r as i32, ch, p.ink);
        }
    }
    im
}

fn draw_posbar(p: &Palette) -> Image {
    let mut im = Image::new(307, 10);
    im.rect(0, 0, 248, 10, p.well);
    im.rect(0, 4, 248, 2, p.body_lo);
    im.rect(0, 5, 248, 1, p.body_hi);
    for (x, down) in [(248, false), (278, true)] {
        button_face(&mut im, p, x, 0, 29, 10, down);
        im.rect(x + 11, 2, 7, 6, if down { p.thumb[1] } else { p.thumb[0] });
        im.rect(x + 13, 3, 3, 4, if down { p.thumb[2] } else { p.thumb[1] });
    }
    im
}

fn draw_slider(p: &Palette, w: usize, frames: usize, balance: bool) -> Image {
    let mut im = Image::new(w, 433);
    for f in 0..frames {
        let y = 15 * f as i32;
        let t = f as f32 / (frames - 1) as f32;
        let (x0, width) = if balance { (9, 38) } else { (0, 68) };
        im.rect(x0, y, width, 13, p.well);
        im.bevel(x0, y, width, 13, p.body_lo, p.body_hi);
        // The groove, lit up to the level.
        let groove = width - 6;
        let lit = if balance { ((groove as f32 / 2.0) * t) as i32 } else { (groove as f32 * t) as i32 };
        for i in 0..groove {
            let on = if balance { i == groove / 2 || ((i - groove / 2).abs() <= lit && lit > 0) } else { i < lit };
            let c = if on { mix(p.fill[0], p.fill[1], i as f32 / groove as f32) } else { p.groove_off };
            im.rect(x0 + 3 + i, y + 5, 1, 3, c);
        }
    }
    for (x, down) in [(15, false), (0, true)] {
        button_face(&mut im, p, x, 422, 14, 11, down);
        im.rect(x + 6, 424, 2, 7, if down { p.accent } else { p.accent_dk });
    }
    im
}

fn draw_monoster(p: &Palette) -> Image {
    let mut im = Image::new(56, 24);
    for (x, w, word) in [(0, 29, "STEREO"), (29, 27, "MONO")] {
        for (y, lit) in [(0, true), (12, false)] {
            im.rect(x, y, w, 12, if lit { p.mono_on_bg } else { p.mono_off_bg });
            im.micro(x + (w - micro_width(word)) / 2, y + 4, word, if lit { p.lit } else { p.mono_off_ink });
        }
    }
    im
}

fn draw_playpaus(p: &Palette) -> Image {
    let mut im = Image::new(48, 9);
    for k in 0..4 {
        im.rect(2 + k, 1 + k, 1, 7 - 2 * k, p.lit);
    }
    im.rect(9 + 2, 1, 2, 7, p.lit);
    im.rect(9 + 6, 1, 2, 7, p.lit);
    im.rect(18 + 2, 2, 5, 5, p.lit);
    im.rect(36, 0, 3, 9, p.stop);
    im.rect(39, 0, 3, 9, p.line[2]);
    im
}

fn draw_toggle(im: &mut Image, p: &Palette, x: i32, y: i32, w: i32, h: i32, label: &str, on: bool, down: bool) {
    button_face(im, p, x, y, w, h, down);
    let c = if on { p.accent } else { p.off_ink };
    let tx = x + (w - text_width(label)) / 2 + i32::from(down);
    im.text(tx, y + (h - 5) / 2 + i32::from(down), label, c);
    if on {
        im.rect(x + 2, y + h - 3, w - 4, 1, p.accent);
    }
}

fn draw_shufrep(p: &Palette) -> Image {
    let mut im = Image::new(92, 85);
    for (state, (on, down)) in [(false, false), (false, true), (true, false), (true, true)].into_iter().enumerate() {
        let y = 15 * state as i32;
        draw_toggle(&mut im, p, 28, y, 47, 15, "SHUFFLE", on, down);
        // Repeat's word is wider than its button: the short one shows.
        im.rect(0, y, 28, 15, if down { p.rpt_dn } else { p.rpt_up });
        im.bevel(0, y, 28, 15, if down { p.body_lo } else { p.body_hi }, if down { p.body_hi } else { p.body_lo });
        let c = if on { p.accent } else { p.off_ink };
        im.text_centred(i32::from(down), y + 5 + i32::from(down), 28, "RPT", c);
        if on {
            im.rect(2, y + 12, 24, 1, p.accent);
        }
    }
    for (state, (on, down)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        let _ = state;
        let y = 61 + 12 * i32::from(on);
        draw_toggle(&mut im, p, 46 * i32::from(down), y, 23, 12, "EQ", on, down);
        draw_toggle(&mut im, p, 23 + 46 * i32::from(down), y, 23, 12, "PL", on, down);
    }
    im
}

fn draw_eqmain(p: &Palette) -> Image {
    let mut im = Image::new(275, 315);
    panel(&mut im, p, 0, 0, 275, 116);
    well(&mut im, p, 85, 16, 115, 21);
    // The preamp slider (14 wide at 21) sits in the middle of its well, the dB marks beside it.
    well(&mut im, p, 19, 36, 18, 68);
    im.text(40, 41, "+12DB", p.label);
    im.text(40, 67, "+0DB", p.label);
    im.text(40, 94, "-12DB", p.label);
    im.text_centred(21, 106, 14, "PREAMP", p.label);
    for (i, name) in ["60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K"].iter().enumerate() {
        // Under its slider (14 wide from 78 + 18 i).
        im.text_centred(78 + 18 * i as i32, 106, 14, name, p.label);
    }
    // The title bars, and the two buttons.
    for (y, on) in [(134, true), (149, false)] {
        im.vgrad(0, y, 275, 14, if on { p.title_on_top } else { p.title_off_top }, if on { p.title_on_bot } else { p.title_off_bot });
        im.rect(0, y, 275, 1, p.body_hi);
        for k in 0..3 {
            im.rect(6, y + 4 + 3 * k, 101, 1, if on { p.ridge_on } else { p.ridge_off });
            im.rect(168, y + 4 + 3 * k, 82, 1, if on { p.ridge_on } else { p.ridge_off });
        }
        im.rect(110, y + 2, 55, 10, if on { p.title_on_bot } else { p.title_off_bot });
        im.text_centred(110, y + 4, 55, "EQUALISER", if on { p.title_ink_on } else { p.title_ink_off });
    }
    for (x, label, w) in [(10, "ON", 26), (36, "AUTO", 32)] {
        for (on, down) in [(false, false), (true, false), (false, true), (true, true)] {
            let ox = x + 59 * i32::from(on) + 118 * i32::from(down);
            draw_toggle(&mut im, p, ox, 119, w, 12, label, on, down);
        }
    }
    for (y, down) in [(164, false), (176, true)] {
        draw_toggle(&mut im, p, 224, y, 44, 12, "PRESETS", down, down);
    }
    // 28 slider backgrounds in two rows of 14, a groove with a gradient (top is boost).
    for f in 0..28i32 {
        let (x, y) = (13 + 15 * (f % 14), 164 + 65 * (f / 14));
        let t = f as f32 / 27.0;
        im.rect(x, y, 14, 63, p.eq_bg);
        im.rect(x + 6, y + 2, 2, 59, p.eq_groove);
        // The groove is lit from the middle out to the level.
        let mid = y + 31;
        let at = y + 3 + (t * 56.0) as i32;
        let (a, b) = (mid.min(at), mid.max(at));
        for yy in a..=b {
            im.rect(x + 6, yy, 2, 1, mix(p.fill[1], p.fill[0], ((yy - y) as f32 / 63.0).clamp(0.0, 1.0)));
        }
        im.rect(x + 3, mid, 8, 1, p.tick);
    }
    for (y, down) in [(164, false), (176, true)] {
        button_face(&mut im, p, 0, y, 11, 11, down);
        im.rect(2, y + 5, 7, 1, if down { p.accent } else { p.accent_dk });
    }
    // The graph's well, the colours its line takes by height, and the preamp's line.
    im.rect(0, 294, 113, 19, p.well);
    for y in 0..19 {
        im.rect(0, 294 + y, 113, 1, if y == 9 { p.eq_groove } else { p.well });
    }
    for y in 0..19 {
        let t = y as f32 / 18.0;
        im.set(115, 294 + y, if t < 0.5 { mix(p.line[0], p.line[1], t * 2.0) } else { mix(p.line[1], p.line[2], (t - 0.5) * 2.0) });
    }
    im.rect(0, 314, 113, 1, p.pre_line);
    im
}

fn draw_pledit(p: &Palette) -> Image {
    let mut im = Image::new(280, 186);
    im.rect(0, 0, 280, 186, p.body);
    for (y, on) in [(0, true), (21, false)] {
        let (top, bot) = if on { (p.title_on_top, p.title_on_bot) } else { (p.title_off_top, p.title_off_bot) };
        for (x, w) in [(0, 25), (26, 100), (127, 25), (153, 25)] {
            im.vgrad(x, y, w, 20, top, bot);
            im.rect(x, y, w, 1, p.body_hi);
        }
        im.rect(0, y, 1, 20, p.body_hi);
        for k in 0..3 {
            im.rect(26, y + 6 + 3 * k, 100, 1, if on { p.ridge_on } else { p.ridge_off });
        }
        im.rect(30, y + 4, 92, 12, if on { p.title_on_bot } else { p.title_off_bot });
        im.text_centred(30, y + 7, 92, "LIMAMP PLAYLIST", if on { p.title_ink_on } else { p.title_ink_off });
        // The window's own buttons in the right corner: shade and close.
        button_face(&mut im, p, 153 + 4, y + 3, 9, 9, false);
        im.rect(153 + 6, y + 6, 5, 3, if on { p.glyph } else { p.label });
        button_face(&mut im, p, 153 + 14, y + 3, 9, 9, false);
        for k in 0..5 {
            im.set(153 + 16 + k, y + 5 + k, if on { p.glyph } else { p.label });
            im.set(153 + 20 - k, y + 5 + k, if on { p.glyph } else { p.label });
        }
    }
    // Side tiles: lines down the edge.
    im.rect(0, 42, 12, 29, p.body);
    im.rect(0, 42, 1, 29, p.body_hi);
    im.rect(10, 42, 2, 29, p.body_lo);
    im.rect(31, 42, 20, 29, p.body);
    im.rect(31, 42, 2, 29, p.body_lo);
    im.rect(49, 42, 2, 29, p.body_lo);
    // Pressed close and collapse sprites.
    button_face(&mut im, p, 52, 42, 9, 9, true);
    button_face(&mut im, p, 62, 42, 9, 9, true);
    // Scroll handles.
    for (x, down) in [(52, false), (61, true)] {
        button_face(&mut im, p, x, 53, 8, 18, down);
        im.rect(x + 2, 59, 4, 1, p.accent_dk);
        im.rect(x + 2, 62, 4, 1, p.accent_dk);
    }
    // The bottom: the tile, and the two corners with their buttons.
    im.vgrad(179, 0, 25, 38, p.body, p.pl_end);
    im.rect(179, 0, 25, 1, p.body_hi);
    im.vgrad(0, 72, 125, 38, p.body, p.pl_end);
    im.rect(0, 72, 125, 1, p.body_hi);
    im.vgrad(126, 72, 150, 38, p.body, p.pl_end);
    im.rect(126, 72, 150, 1, p.body_hi);
    for (i, label) in ["ADD", "REM", "SEL", "MISC"].iter().enumerate() {
        let x = 11 + 29 * i as i32;
        button_face(&mut im, p, x, 72 + 10, 25, 18, false);
        im.text_centred(x, 72 + 10 + 6, 25, label, p.glyph);
    }
    button_face(&mut im, p, 126 + 150 - 46, 72 + 10, 25, 18, false);
    im.text_centred(126 + 150 - 46, 72 + 10 + 6, 25, "LIST", p.glyph);
    well(&mut im, p, 126 + 6, 72 + 10, 92, 18);
    // The playlist's shade-mode strip.
    for (x, y, w) in [(72, 42, 25), (72, 57, 25), (99, 57, 50), (99, 42, 50)] {
        im.vgrad(x, y, w, 14, p.strip_top, p.title_on_bot);
        im.rect(x, y, w, 1, p.body_hi);
    }
    im
}

#[cfg(test)]
pub mod tests {
    #[test]
    fn limamps_own_light_and_dark_come_out_as_the_plain_formulas_give_them() {
        // Making a palette readable only acts on what falls short, so the two own looks are not touched by it.
        for light in [false, true] {
            let t = crate::limamp_look::theme_colours(light);
            assert_eq!(super::Palette::from_theme(&t), super::Palette::from_theme_drawn(&t), "light {light}");
        }
    }

    const GREY_FINGERPRINT: u64 = 13_753_662_385_994_338_020;
    use super::*;

    /// A zip with the files stored (not compressed), for tests that need a skin of their own.
    pub fn stored_zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        fn crc(data: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &b in data {
                c ^= u32::from(b);
                for _ in 0..8 {
                    c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
                }
            }
            !c
        }
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, data) in files {
            let offset = out.len() as u32;
            let sum = crc(data);
            out.extend_from_slice(&[0x50, 0x4B, 3, 4, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&sum.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            directory.extend_from_slice(&[0x50, 0x4B, 1, 2, 20, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            directory.extend_from_slice(&sum.to_le_bytes());
            directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&[0x50, 0x4B, 5, 6, 0, 0, 0, 0]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend_from_slice(&start.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    /// A tiny skin of its own: a main.bmp in red, a numbers.bmp in blue, and colour files.
    pub fn tiny_skin() -> Vec<u8> {
        let mut main = Image::new(275, 116);
        main.rect(0, 0, 275, 116, [200, 0, 0]);
        let mut numbers = Image::new(99, 13);
        numbers.rect(0, 0, 99, 13, [0, 0, 220]);
        stored_zip(&[
            ("Tiny/MAIN.BMP", encode_bmp(&main)),
            ("tiny/Numbers.bmp", encode_bmp(&numbers)),
            ("tiny/viscolor.txt", b"1,2,3,\n4, 5, 6 // dots\n".to_vec()),
            ("tiny/PLEDIT.TXT", b"[Text]\nNormal=#112233\nCurrent=#FFFFFF\nNormalbg=#000000\nSelectedbg=#0000FF\nFont=Arial\n".to_vec()),
        ])
    }

    #[test]
    fn the_own_skin_has_every_sheet_big_enough_for_its_sprites() {
        let skin = Skin::own();
        for s in [MAIN_BG, TITLE_ON, TITLE_OFF, SHADE_ON, BTN_CLOSE, pressed(BTN_SHADE), cbutton(4, true), eject(true), digit(9), MINUS, POS_THUMB_DOWN, volume_bg(27), balance_bg(27), slider_thumb(Sheet::Volume, true), stereo(false), mono(true), IND_STOP, shuffle(true, true), repeat(true, true), toggle(0, true, true), toggle(1, false, false), EQ_BG, EQ_TITLE_OFF, eq_slider(27), eq_thumb(true), eq_on(true, true), eq_auto(true, true), eq_presets(true), EQ_GRAPH, EQ_PREAMP_LINE, PL_CORNER_L, PL_TITLE, PL_BOTTOM_R, PL_SCROLL_DOWN, PL_SHADE_R, glyph_sprite('?'), glyph_sprite('#')] {
            assert!(skin.has(s), "{s:?}");
        }
        assert!(!skin.is_classic());
    }

    #[test]
    fn the_font_cells_follow_the_classic_layout() {
        assert_eq!(text_cell('a'), (0, 0));
        assert_eq!(text_cell('Z'), (25, 0));
        assert_eq!(text_cell('"'), (26, 0));
        assert_eq!(text_cell('5'), (5, 1));
        assert_eq!(text_cell(':'), (12, 1));
        assert_eq!(text_cell('?'), (3, 2));
        assert_eq!(text_cell('\u{4e2d}'), (3, 2), "what isn't in the sheet shows as a question mark");
        assert_eq!(glyph_rows('H')[0], 0b1001);
        assert_eq!(glyph_rows('h'), glyph_rows('H'));
        // The digit 1's cell at the minus sign's place is unlit; the 2's is lit: that's how the minus is made.
        let skin = Skin::own();
        let n = &skin.sheets[&Sheet::Numbers];
        assert_ne!(n.get(20, 6), n.get(9, 6));
    }

    #[test]
    fn a_bitmap_goes_round_and_odd_ones_are_refused() {
        let mut im = Image::new(5, 3);
        im.set(0, 0, [255, 0, 0]);
        im.set(4, 2, [0, 0, 255]);
        let bytes = encode_bmp(&im);
        let back = decode_bmp(&bytes).unwrap();
        assert_eq!(back.get(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(back.get(4, 2), Some([0, 0, 255, 255]));
        assert!(decode_bmp(b"PNG").is_err());
        assert!(decode_bmp(&bytes[..40]).is_err());
        let mut rle = bytes.clone();
        rle[30] = 1;
        assert!(decode_bmp(&rle).is_err(), "compressed bitmaps are left to the own skin");
        // An 8-bit bitmap with a palette.
        let mut eight = Vec::new();
        eight.extend_from_slice(b"BM");
        eight.extend_from_slice(&[0; 8]);
        eight.extend_from_slice(&(54u32 + 8).to_le_bytes());
        eight.extend_from_slice(&40u32.to_le_bytes());
        eight.extend_from_slice(&2u32.to_le_bytes());
        eight.extend_from_slice(&1u32.to_le_bytes());
        eight.extend_from_slice(&1u16.to_le_bytes());
        eight.extend_from_slice(&8u16.to_le_bytes());
        eight.extend_from_slice(&[0; 16]);
        eight.extend_from_slice(&2u32.to_le_bytes());
        eight.extend_from_slice(&[0; 4]);
        eight.extend_from_slice(&[0, 0, 255, 0, 255, 0, 0, 0]); // blue-green-red order: red, then blue
        eight.extend_from_slice(&[0, 1, 0, 0]);
        let e = decode_bmp(&eight).unwrap();
        assert_eq!((e.get(0, 0), e.get(1, 0)), (Some([255, 0, 0, 255]), Some([0, 0, 255, 255])));
    }

    #[test]
    fn a_classic_skin_replaces_what_it_has_and_keeps_the_rest() {
        let skin = Skin::from_wsz(tiny_skin(), "Tiny").unwrap();
        assert!(skin.is_classic());
        assert_eq!(skin.from_skin.len(), 2);
        assert_eq!(skin.sheets[&Sheet::Main].get(10, 10), Some([200, 0, 0, 255]), "main.bmp found whatever the case or folder");
        assert_eq!(skin.sheets[&Sheet::Numbers].get(5, 5), Some([0, 0, 220, 255]));
        assert_eq!(skin.sheets[&Sheet::CButtons], Skin::own().sheets[&Sheet::CButtons], "the buttons are LimAmp's own");
        assert_eq!(skin.vis[0], [1, 2, 3]);
        assert_eq!(skin.vis[1], [4, 5, 6]);
        assert_eq!(skin.pl.normal, [0x11, 0x22, 0x33]);
        assert_eq!(skin.pl.selected_bg, [0, 0, 255]);
        assert!(Skin::from_wsz(b"not a zip".to_vec(), "x").is_err());
        let empty = stored_zip(&[("readme.txt", b"hello".to_vec())]);
        assert!(Skin::from_wsz(empty, "x").is_err());
    }

    /// A fingerprint of a skin's sheets (FNV-1a over every pixel of each in order), to see that a skin is as it was.
    pub fn fingerprint(skin: &Skin) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for sheet in Sheet::ALL {
            let im = &skin.sheets[&sheet];
            for v in [im.w as u64, im.h as u64].into_iter().chain(im.px.iter().flat_map(|p| p.iter().map(|b| u64::from(*b)))) {
                h = (h ^ v).wrapping_mul(0x100_0000_01b3);
            }
        }
        h
    }

    #[test]
    fn grey_is_the_own_skin_as_last_laid_out_to_the_pixel() {
        assert_eq!(fingerprint(&Skin::own()), GREY_FINGERPRINT);
        assert_eq!(fingerprint(&Skin::drawn("x", &Palette::grey())), GREY_FINGERPRINT);
        let skin = Skin::own();
        assert_eq!(skin.vis[0], [6, 9, 6]);
        assert_eq!(skin.vis[2], [244, 213, 60]);
        assert_eq!(skin.vis[23], [255, 246, 170]);
        assert_eq!(skin.pl, PlColours { normal: [196, 210, 170], current: [255, 246, 170], normal_bg: [10, 14, 10], selected_bg: [58, 74, 34] });
    }

    // -----------------------------------------------------------------------------------------------------------
    // Layout of the own skins' labels

    const SENTINEL: Rgb = [255, 0, 255];

    /// The three own palettes, with every colour a label or lit mark is drawn in turned into one that nothing else is
    /// drawn in, so a test can find the ink.
    fn inked_palettes() -> Vec<(&'static str, Palette)> {
        let look = |p: Palette| Palette {
            ink: SENTINEL,
            label: SENTINEL,
            mark: SENTINEL,
            accent: SENTINEL,
            glyph: SENTINEL,
            glyph_down: SENTINEL,
            off_ink: SENTINEL,
            title_ink_on: SENTINEL,
            title_ink_off: SENTINEL,
            mono_off_ink: SENTINEL,
            lemon: SENTINEL,
            lemon_lt: SENTINEL,
            lemon_dk: SENTINEL,
            leaf: SENTINEL,
            lit: SENTINEL,
            lit_dk: SENTINEL,
            lit_lt: SENTINEL,
            ..p
        };
        vec![
            ("grey", look(Palette::grey())),
            ("light", look(Palette::from_theme(&crate::limamp_look::theme_colours(true)))),
            ("dark", look(Palette::from_theme(&crate::limamp_look::theme_colours(false)))),
        ]
    }

    /// The box of the ink (left, top, right, bottom, all included) inside a rectangle of a sheet, as offsets from the
    /// rectangle's corner.
    fn ink_in(im: &Image, x: usize, y: usize, w: usize, h: usize) -> Option<(i32, i32, i32, i32)> {
        let mut found: Option<(i32, i32, i32, i32)> = None;
        for yy in 0..h {
            for xx in 0..w {
                if im.get(x + xx, y + yy) == Some(rgba(SENTINEL)) {
                    let (xx, yy) = (xx as i32, yy as i32);
                    found = Some(found.map_or((xx, yy, xx, yy), |f| (f.0.min(xx), f.1.min(yy), f.2.max(xx), f.3.max(yy))));
                }
            }
        }
        found
    }

    fn ink_of(skin: &Skin, s: Sprite) -> Option<(i32, i32, i32, i32)> {
        ink_in(&skin.sheets[&s.sheet], s.x.into(), s.y.into(), s.w.into(), s.h.into())
    }

    #[test]
    fn the_own_skins_text_sprites_hold_their_ink_with_room_to_spare() {
        let mut checked = 0;
        for (name, p) in inked_palettes() {
            let skin = Skin::drawn(name, &p);
            let mut sprites = vec![];
            for lit in [false, true] {
                sprites.push(("stereo", stereo(lit)));
                sprites.push(("mono", mono(lit)));
            }
            for on in [false, true] {
                for down in [false, true] {
                    sprites.extend([("shuffle", shuffle(on, down)), ("repeat", repeat(on, down)), ("eq", toggle(0, on, down)), ("pl", toggle(1, on, down)), ("on", eq_on(on, down)), ("auto", eq_auto(on, down))]);
                }
            }
            sprites.extend([("presets", eq_presets(false)), ("presets", eq_presets(true))]);
            // The playlist's buttons: ADD, REM, SEL, MISC and LIST.
            for x in [11, 40, 69, 98, 230] {
                sprites.push(("playlist button", sp(PlEdit, x, 82, 25, 18)));
            }
            for (what, s) in sprites {
                let (l, t, r, b) = ink_of(&skin, s).unwrap_or_else(|| panic!("{name} {what} {s:?} has no ink"));
                assert!(l >= 1 && t >= 1 && r <= i32::from(s.w) - 2 && b <= i32::from(s.h) - 2, "{name} {what} {s:?}: ink {l},{t} to {r},{b} is too close to the edge");
                // Centred across: the gaps either side differ by one at most, once the pressed ones' step is allowed for.
                let (gl, gr) = (l, i32::from(s.w) - 1 - r);
                assert!((gl - gr).abs() <= 2, "{name} {what} {s:?}: gaps {gl} and {gr}");
                checked += 1;
            }
        }
        assert!(checked > 100);
    }

    #[test]
    fn the_own_skins_main_window_labels_sit_in_their_boxes() {
        for (name, p) in inked_palettes() {
            let main = &draw_sheet(Sheet::Main, &p);
            // KBPS and KHZ in the display strip (110 to 205 across, 41 to 49 down): a pixel clear all round, and level.
            for (x, w) in [(128usize, 19usize), (168, 14)] {
                let (l, t, r, b) = ink_in(main, x - 2, 41, w + 4, 9).unwrap();
                assert!(t >= 1 && b <= 7, "{name}: {t} {b}");
                assert_eq!((t, b), (2, 6), "{name}: rows of the text in the strip");
                assert_eq!((l, r), (2, w as i32 + 1), "{name}: the text's own width");
            }
            // The clutter bar's letters: centred in the well, which is 11 to 19 across.
            let (l, _, r, _) = ink_in(main, 11, 21, 9, 44).unwrap();
            assert!((l - (8 - r)).abs() <= 1, "{name}: clutter bar letters at {l} to {r}");
            // The player's name, under the lemon: a pixel of body either side of the window's edge bevel at least.
            let (l, t, r, b) = ink_in(main, 230, 107, 45, 8).unwrap();
            assert!(230 + r <= 271 && b <= 6 && t >= 0, "{name}: logo name {l} {r}");
            let (ll, _, lr, _) = ink_in(main, 245, 90, 25, 16).unwrap();
            let (lc, nc) = (f64::from(245 + ll + 245 + lr) / 2.0, f64::from(230 + l + 230 + r) / 2.0);
            assert!((lc - nc).abs() <= 1.0, "{name}: lemon centre {lc}, name centre {nc}");
        }
    }

    #[test]
    fn the_own_skins_titles_are_centred_in_their_gaps() {
        for (name, p) in inked_palettes() {
            let skin = Skin::drawn(name, &p);
            let eq = &skin.sheets[&Sheet::EqMain];
            let mut titles = vec![];
            // The main window's name and lemon, and the equaliser's name: plates from 110 to 164 across the bar.
            for on in [true, false] {
                let t = if on { TITLE_ON } else { TITLE_OFF };
                titles.push(("main", ink_of(&skin, t).unwrap(), 110, 55));
                let t = if on { EQ_TITLE_ON } else { EQ_TITLE_OFF };
                titles.push(("equaliser", ink_in(eq, 0, t.y.into(), 275, 14).unwrap(), 110, 55));
                let t = sp(PlEdit, 26, if on { 0 } else { 21 }, 100, 20);
                titles.push(("playlist", ink_of(&skin, t).unwrap(), 4, 92));
            }
            for (what, (l, _, r, _), plate, width) in titles {
                let (gl, gr) = (l - plate, plate + width - 1 - r);
                assert!(gl >= 2 && gr >= 2 && (gl - gr).abs() <= 1, "{name} {what}: gaps {gl} and {gr} in the plate");
            }
            // The plate itself is centred on the bar, between the menu and the window buttons' stripes.
            assert_eq!(110 + 55 / 2, 275 / 2);
        }
    }

    #[test]
    fn the_equaliser_labels_sit_under_their_sliders() {
        for (name, p) in inked_palettes() {
            let eq = draw_sheet(Sheet::EqMain, &p);
            for i in 0..10 {
                let x = 78 + 18 * i;
                let (l, t, r, b) = ink_in(&eq, x - 2, 105, 18, 8).unwrap();
                // Centred on the slider's groove (the pair of columns 6 and 7 of the 14).
                assert!(((l - 2) + (r - 2) - 13).abs() <= 1, "{name} band {i}: {l} to {r}");
                assert_eq!((t, b), (1, 5), "{name} band {i} rows");
            }
            // The preamp's name is centred under its slider and the marks stay clear of the well.
            let (l, _, r, _) = ink_in(&eq, 8, 105, 40, 8).unwrap();
            assert!(((8 + l) + (8 + r) - 56).abs() <= 1, "{name}: PREAMP at {l} to {r}");
            let (l, ..) = ink_in(&eq, 38, 36, 38, 68).unwrap();
            assert!(l >= 2, "{name}: the dB marks touch the preamp's well");
        }
    }

    #[test]
    fn the_time_has_its_colon() {
        for (name, p) in inked_palettes() {
            let main = draw_sheet(Sheet::Main, &p);
            // Between the minutes' digits (48 and 60, their ink ending at 66) and the seconds' (78 and 90): two dots,
            // one above the middle of the digits (26 to 38) and one below, in the middle of the gap.
            for (x, y) in [(71, 29), (72, 30), (71, 34), (72, 35)] {
                assert_eq!(main.get(x, y), Some(rgba(SENTINEL)), "{name}: colon dot at {x},{y}");
            }
            assert_ne!(main.get(71, 32), Some(rgba(SENTINEL)));
            for x in [69, 74] {
                assert_ne!(main.get(x, 29), Some(rgba(SENTINEL)), "{name}: nothing beside the colon at {x}");
            }
        }
    }

    #[test]
    fn the_own_digits_leave_room_right_of_the_seconds_and_winamps_minus_is_whole() {
        for (name, p) in inked_palettes() {
            let numbers = draw_sheet(Sheet::Numbers, &p);
            for n in 0..10 {
                // The two right columns of each cell are empty (but for the 2's middle, which is the minus).
                for y in (0..13).filter(|y| n != 2 || *y != 6) {
                    for x in 7..9 {
                        assert_eq!(numbers.get(9 * n + x, y), Some([0, 0, 0, 0]), "{name}: digit {n} at {x},{y}");
                    }
                }
            }
            // The seconds' last digit (at 90) then ends at 96, leaving 12 pixels before the display's edge (at 109).
            let last_ink = (0..9).rev().find(|x| (0..13).any(|y| numbers.get(*x, y) != Some([0, 0, 0, 0]))).unwrap();
            assert!(109 - (90 + last_ink + 1) >= 12, "{name}");
            // Winamp's minus, the 5 pixels from (20, 6), is lit all along.
            for x in 20..25 {
                assert_eq!(numbers.get(x, 6), Some(rgba(SENTINEL)), "{name}: the minus at {x}");
            }
        }
    }

    #[test]
    fn the_condensed_font_is_narrower_and_the_signs_fit() {
        assert_eq!(micro_width("STEREO"), 23);
        assert_eq!(micro_width("MONO"), 15);
        assert!(text_width("STEREO") + 2 > i32::from(stereo(true).w) - 1, "the normal font would not fit");
        assert_eq!(text_width("LIMAMP"), 29);
    }
}

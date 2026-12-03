//! The consoles' formats: Nintendo's (NES, Game Boy, Game Boy Color, SNES) and Sega's (Master System, Game Gear,
//! Mega Drive). Most keep their colours in palette banks, a few small palettes of which each 8x8 tile (or the NES's
//! 16x16 area) takes one; see `banks`.

use super::format::{CellRule, Format, base};
use super::palette::Rgb;

/// The colours of a machine in the palette library.
fn library(name: &str) -> Vec<Rgb> {
    super::palette_library::library().iter().find(|e| e.name == name).map(|e| e.colours.clone()).unwrap_or_default()
}

/// The NES's 2C02 picture chip's 64 colours, as the palette library has them (data/palettes/nes.gpl): the widely
/// published set many emulators started from, not a measurement of one console. Its blacks repeat ($0D, $0E, $0F and
/// the rest), so it has 55 different colours; the 2C02 itself shows 54, as its $20 and $30 are the same white.
pub fn nes_pool() -> Vec<Rgb> {
    library("Nintendo NES")
}

/// A rule of banks: `count` palettes of `size`, one to each `cell` by `cell` tile; with `see_through`, each bank's
/// first entry shows the backdrop.
fn banked(cell: usize, count: usize, size: usize, see_through: bool) -> CellRule {
    let max = if see_through { size - 1 } else { size };
    CellRule { width: cell, height: cell, max, shared_bright: false, background: see_through, banks: Some((count, size)) }
}

/// The NES's pixels are 8:7, as on a 4:3 screen; so are the SNES's, the Master System's and the Mega Drive's at 256
/// pixels across.
const EIGHT_SEVEN: f32 = 8.0 / 7.0;

pub fn nintendo() -> Vec<Format> {
    let g = "Nintendo";
    let pool = nes_pool();
    // The NES starts with a black backdrop ($0F) and four palettes: greys, reds, greens and blues (the see-through
    // places, 4, 8 and 12, show the backdrop and are black too).
    let start: Vec<Rgb> = [0x0F, 0x00, 0x10, 0x30, 0x0F, 0x06, 0x16, 0x27, 0x0F, 0x09, 0x19, 0x29, 0x0F, 0x01, 0x11, 0x21].iter().map(|&i| pool.get(i).copied().unwrap_or([0, 0, 0])).collect();
    let nes = |id, name, (w, h): (usize, usize), cell: usize, sheet: bool| {
        let mut f = base(id, g, name, w, h, 16, 8);
        f.palette = start.clone();
        f.pool = pool.clone();
        f.aspect = EIGHT_SEVEN;
        f.cells = Some(banked(cell, 4, 4, true));
        if sheet {
            f.transparent = Some(0);
            f.size_fixed = false;
            f.starts_clear = true;
        }
        f
    };
    // The Game Boy's four shades, lightest first as the hardware numbers them (shade 0 is the lightest).
    let mut greens = library("Game Boy");
    greens.reverse();
    let mut gb = base("gb", g, "Game Boy 160x144, 4 shades of green (2 bits a pixel)", 160, 144, 4, 8);
    gb.palette = greens;
    gb.fixed = true;
    gb.planes = 2;
    let gbc = |id, name, (w, h): (usize, usize), sprites: bool| {
        let mut f = base(id, g, name, w, h, 32, 5);
        f.cells = Some(banked(8, 8, 4, sprites));
        if sprites {
            f.transparent = Some(0);
            f.size_fixed = false;
            f.starts_clear = true;
        }
        f
    };
    let mut mode1 = base("snes-mode1", g, "SNES mode 1 256x224: 8 palettes of 15 and see-through from 32,768 colours, one per 8x8 tile", 256, 224, 128, 5);
    mode1.aspect = EIGHT_SEVEN;
    mode1.cells = Some(banked(8, 8, 16, true));
    mode1.transparent = Some(0);
    let mut mode7 = base("snes-mode7", g, "SNES mode 7 256x224, 256 of 32,768 colours", 256, 224, 256, 5);
    mode7.aspect = EIGHT_SEVEN;
    vec![
        nes("nes", "NES 256x240: 4 palettes of 3 and a shared backdrop, from 64 colours, one per 16x16 area", (256, 240), 16, false),
        nes("nes-sprites", "NES sprite sheet: 4 palettes of 3 and see-through, one per 8x8 sprite", (128, 128), 8, true),
        gb,
        gbc("gbc", "Game Boy Color 160x144: 8 palettes of 4 from 32,768 colours, one per 8x8 tile", (160, 144), false),
        gbc("gbc-sprites", "Game Boy Color sprite sheet: 8 palettes of 3 and see-through, one per 8x8 sprite", (128, 128), true),
        mode1,
        mode7,
    ]
}

pub fn sega() -> Vec<Format> {
    let g = "Sega";
    // The Master System and Game Gear: two palettes of 16 (the second is the sprites'), and a tile may use either.
    let two_of_sixteen = |id, name, (w, h): (usize, usize), depth: u8, aspect: f32| {
        let mut f = base(id, g, name, w, h, 32, depth);
        f.aspect = aspect;
        f.cells = Some(banked(8, 2, 16, false));
        f
    };
    // The Mega Drive: four palettes of 15 and see-through, of 9-bit colour. Its H40 mode's pixels are 32:35.
    let mega = |id, name, w: usize, aspect: f32| {
        let mut f = base(id, g, name, w, 224, 64, 3);
        f.aspect = aspect;
        f.cells = Some(banked(8, 4, 16, true));
        f.transparent = Some(0);
        f
    };
    vec![
        two_of_sixteen("sms", "Master System 256x192: 2 palettes of 16 from 64 colours, either for each 8x8 tile", (256, 192), 2, EIGHT_SEVEN),
        two_of_sixteen("game-gear", "Game Gear 160x144: 2 palettes of 16 from 4096 colours, either for each 8x8 tile", (160, 144), 4, 1.0),
        mega("mega-drive-320", "Mega Drive / Genesis 320x224: 4 palettes of 15 and see-through from 512 colours, one per 8x8 tile", 320, 32.0 / 35.0),
        mega("mega-drive-256", "Mega Drive / Genesis 256x224: 4 palettes of 15 and see-through from 512 colours, one per 8x8 tile", 256, EIGHT_SEVEN),
    ]
}

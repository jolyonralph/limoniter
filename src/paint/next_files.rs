//! Paint's Spectrum Next pictures as the Next's own files, as the old Layer 2 painter made them: a picture of one of
//! the Next presets (Layer 2 at 256x192, 320x256 or 640x256, or LoRes) turned into the Next's screen (`NextScreen`,
//! its pixels and 9-bit palette) and back. From that come the `.nxi`, the pixels and palette apart (`.sl2` or `.slr`
//! and `.nxp`), the BMP, the PNG, the `.nex` that shows it, and all of them with the sjasmplus source, byte for byte
//! what the painter wrote. Also the Next's palette at reset, `.nxp` palettes, the mode changed keeping what fits, and
//! what the status line says of a pixel (its colour, and the byte it is kept in with its 16K bank and address).

use super::editor::new_page;
use super::format::preset;
use super::page::{Page, Surface};
use crate::next_screen::{self, NextMode, NextScreen};

/// The Paint preset of each of the Next's screen modes.
pub fn id_of(mode: NextMode) -> &'static str {
    match mode {
        NextMode::Layer2 => "next-layer2-256",
        NextMode::Layer2Wide => "next-layer2-320",
        NextMode::Layer2Hi => "next-layer2-640",
        NextMode::LoRes => "next-lores",
    }
}

/// The Next screen mode of a Paint preset, if it is one.
pub fn mode_of(id: &str) -> Option<NextMode> {
    NextMode::ALL.into_iter().find(|&m| id_of(m) == id)
}

/// Whether the name is one of the Next's screen files, which open as a picture of their mode.
pub fn is_next_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".nxi", ".sl2", ".slr", ".nxi640"].iter().any(|e| lower.ends_with(e))
}

/// The picture as the Next's screen: what is seen of it, and its palette as 9-bit colours.
pub fn screen_of(page: &Page) -> Option<NextScreen> {
    let mode = mode_of(page.format.id)?;
    if (page.width, page.height) != mode.size() || !page.is_indexed() {
        return None;
    }
    let pixels = super::flatten::flatten(page).index;
    let mut palette: Vec<u16> = page.palette.colours.iter().map(|&c| next_screen::nearest_value(c)).collect();
    palette.resize(256, 0);
    Some(NextScreen { mode, pixels, palette })
}

/// A Next screen as a one-layer picture of its mode, with its palette.
pub fn page_of(screen: &NextScreen) -> Option<Page> {
    let mut page = new_page(preset(id_of(screen.mode))?);
    let count = page.palette.len();
    for (i, &v) in screen.palette.iter().take(count).enumerate() {
        page.palette.set(i as u8, next_screen::rgb(v));
    }
    let layer = &mut page.layers[0];
    layer.surface = Surface::Indexed(screen.pixels.iter().map(|&p| if usize::from(p) < count { p } else { 0 }).collect());
    layer.mask.fill(255);
    Some(page)
}

/// A Next screen file (`.nxi`, `.sl2`, `.slr`, or a BMP of one of its sizes) as a picture.
pub fn load(name: &str, bytes: &[u8]) -> Result<Page, String> {
    let screen = NextScreen::read(name, bytes)?;
    page_of(&screen).ok_or_else(|| crate::i18n::tr("The screen couldn't be read.").to_string())
}

/// The Next's palette at reset, as colours for the picture's palette (16 greys for 640x256, as the painter's).
pub fn reset_palette(mode: NextMode) -> Vec<[u8; 3]> {
    NextScreen::new(mode).palette.iter().take(mode.colours()).map(|&v| next_screen::rgb(v)).collect()
}

/// A palette file's colours: 512 bytes of two each (an `.nxp`), or 256 of RRRGGGBB alone. None when too short.
pub fn palette_file(bytes: &[u8]) -> Option<Vec<[u8; 3]>> {
    (bytes.len() >= 256).then(|| next_screen::palette_from_bytes(bytes).into_iter().map(next_screen::rgb).collect())
}

/// What the status line says of a pixel of a Next picture: its colour's number and 9-bit value, and the byte it is
/// kept in, with its 16K bank and the address in it.
pub fn status(page: &Page, (x, y): (i32, i32)) -> Option<String> {
    let mode = mode_of(page.format.id)?;
    let (w, h) = mode.size();
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return None;
    }
    let (x, y) = (x as usize, y as usize);
    let layer = &page.layers[page.current];
    let index = match &layer.surface {
        Surface::Indexed(v) => v.get(y * layer.width + x).copied().unwrap_or(0),
        Surface::Rgb(_) => return None,
    };
    let value = next_screen::nearest_value(page.palette.get(index));
    let colour = crate::i18n::tf!("colour {index} (${value:03X})");
    // Where the Next keeps the byte: Layer 2 from 16K bank 9 on, a row at a time at 256x192 and down the columns
    // at 320 and 640; LoRes in bank 5, its top half at $4000 and its bottom at $6000.
    let (bank, address, byte) = match mode {
        NextMode::LoRes => {
            let offset = y * 128 + x;
            (5, if y < 48 { 0x4000 + offset } else { 0x6000 + offset - 6144 }, offset)
        }
        NextMode::Layer2 => {
            let offset = y * 256 + x;
            (9 + offset / 16384, offset % 16384, offset)
        }
        NextMode::Layer2Wide => {
            let offset = x * 256 + y;
            (9 + offset / 16384, offset % 16384, offset)
        }
        NextMode::Layer2Hi => {
            let offset = (x / 2) * 256 + y;
            (9 + offset / 16384, offset % 16384, offset)
        }
    };
    Some(crate::i18n::tf!("{colour}  byte {byte} in bank {bank} at ${address:04X}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen with every colour used and a palette with odd ninth bits.
    fn busy(mode: NextMode) -> NextScreen {
        let mut s = NextScreen::new(mode);
        let n = mode.colours();
        for (i, p) in s.pixels.iter_mut().enumerate() {
            *p = ((i * 7 + i / 13) % n) as u8;
        }
        for (i, v) in s.palette.iter_mut().enumerate().take(n) {
            *v = ((i * 37 + 5) % 512) as u16;
        }
        s
    }

    #[test]
    fn every_nine_bit_colour_comes_back_the_same() {
        for v in 0..512u16 {
            assert_eq!(next_screen::nearest_value(next_screen::rgb(v)), v);
        }
    }

    #[test]
    fn a_next_screen_goes_through_paint_unchanged_and_saves_the_same_bytes() {
        for mode in NextMode::ALL {
            let screen = busy(mode);
            let page = page_of(&screen).unwrap();
            assert_eq!(page.format.id, id_of(mode));
            let back = screen_of(&page).unwrap();
            assert_eq!(back.pixels, screen.pixels, "{mode:?}");
            assert_eq!(back.palette[..mode.colours()], screen.palette[..mode.colours()], "{mode:?}");
            // What the painter saved, file for file (the PNG and the program included).
            let (ours, painters) = (back.everything("pic"), screen.everything("pic"));
            assert_eq!(ours.len(), painters.len());
            for ((a, x), (b, y)) in ours.iter().zip(&painters) {
                assert_eq!(a, b);
                assert!(x == y, "{mode:?}: {a} differs");
            }
            // And it opens again from its .nxi.
            let opened = load("pic.nxi", &screen.nxi()).unwrap();
            assert_eq!(screen_of(&opened).unwrap().nxi(), screen.nxi());
        }
    }

    #[test]
    fn the_status_says_where_the_byte_is() {
        let page = page_of(&busy(NextMode::Layer2)).unwrap();
        let s = status(&page, (5, 70)).unwrap();
        assert!(s.contains("bank 10") && s.contains("$0605"), "{s}");
        let page = page_of(&busy(NextMode::Layer2Wide)).unwrap();
        let s = status(&page, (64, 3)).unwrap();
        assert!(s.contains("bank 10") && s.contains("$0003"), "{s}");
        let page = page_of(&busy(NextMode::LoRes)).unwrap();
        let s = status(&page, (1, 50)).unwrap();
        assert!(s.contains("bank 5") && s.contains(&format!("${:04X}", 0x6000 + 2 * 128 + 1)), "{s}");
        assert!(status(&page, (128, 0)).is_none());
    }

    #[test]
    fn palettes_open_and_reset() {
        let bytes: Vec<u8> = (0..512).map(|i| (i % 256) as u8).collect();
        let colours = palette_file(&bytes).unwrap();
        assert_eq!(colours.len(), 256);
        assert!(palette_file(&[0; 100]).is_none());
        assert_eq!(reset_palette(NextMode::Layer2Hi).len(), 16);
        assert_eq!(reset_palette(NextMode::Layer2)[0xE3], next_screen::rgb(0xE3 << 1 | 1));
    }
}

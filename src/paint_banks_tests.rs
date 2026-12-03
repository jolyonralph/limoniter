//! Loading a picture into a machine with palette banks: every tile comes out in one bank.

use super::paint_import::{self, Colours, Options, Placing};
use crate::paint::banks;
use crate::paint::page::Surface;
use crate::quantise::{Dither, Image};

/// Soft coloured areas with fine texture, a little like a photograph.
fn photo(w: usize, h: usize) -> Image {
    let rgba = (0..w * h)
        .flat_map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let r = 128.0 + 100.0 * (x * 7.0).sin() * (y * 3.0).cos() + 30.0 * (x * 150.0 + y * 40.0).sin();
            let g = 110.0 + 90.0 * (y * 5.0 + x * 2.0).sin() + 30.0 * (y * 130.0 - x * 60.0).cos();
            let b = 90.0 + 80.0 * ((x - 0.5).hypot(y - 0.4) * 9.0).cos() + if x > 0.6 && y > 0.5 { 60.0 } else { 0.0 };
            [r.clamp(0.0, 255.0) as u8, g.clamp(0.0, 255.0) as u8, b.clamp(0.0, 255.0) as u8, 255]
        })
        .collect();
    Image { width: w, height: h, rgba }
}

/// The average Oklab distance between the picture (stretched to the page) and what the conversion shows.
fn error(page: &crate::paint::page::Page, image: &Image, shown: &[[u8; 3]]) -> f32 {
    let pixels = crate::quantise::scale(image, page.width, page.height, page.aspect, crate::quantise::Fit::Stretch, crate::quantise::Filter::Lanczos);
    let total: f32 = pixels.iter().zip(shown).map(|(p, s)| crate::quantise::distance(crate::quantise::oklab(*p), crate::quantise::oklab(crate::quantise::as_f32(*s))).sqrt()).sum();
    total / pixels.len() as f32
}

/// Converts the picture to a new page of the preset, and checks every tile keeps to one bank.
fn converted(id: &str, colours: Colours, dither: Dither) -> (crate::paint::page::Page, Vec<u8>, Option<crate::paint::palette::Palette>) {
    let page = crate::paint::editor::new_page(crate::paint::format::preset(id).unwrap());
    let mut o = Options::for_page(&page);
    o.placing = Placing::Stretch;
    o.colours = colours;
    o.dither = dither;
    let made = paint_import::convert(&page, &photo(200, 150), "x", &o);
    let Surface::Indexed(indices) = made.layer.surface else { panic!("indexed") };
    let rule = page.format.cells.unwrap();
    let backdrop = rule.background.then_some(page.background);
    for cy in 0..page.height.div_ceil(rule.height) {
        for cx in 0..page.width.div_ceil(rule.width) {
            let tile: Vec<u8> = (cy * rule.height..((cy + 1) * rule.height).min(page.height)).flat_map(|y| (cx * rule.width..((cx + 1) * rule.width).min(page.width)).map(move |x| (x, y))).map(|(x, y)| indices[y * page.width + x]).collect();
            assert!(banks::valid(&rule, backdrop, &tile), "{id} {colours:?}: tile {cx},{cy} has {tile:?}");
        }
    }
    (page, indices, made.palette)
}

#[test]
fn converting_to_the_mega_drive_gives_every_tile_one_bank() {
    for dither in [Dither::FloydSteinberg, Dither::Ordered, Dither::None] {
        let (page, indices, palette) = converted("mega-drive-320", Colours::Best, dither);
        let palette = palette.expect("the banks' colours are found from the picture");
        let rule = page.format.cells.unwrap();
        let used: std::collections::BTreeSet<usize> = indices.iter().filter_map(|&i| banks::bank_of(&rule, i).filter(|_| i % 16 != 0)).collect();
        assert!(used.len() >= 3, "{dither:?}: the picture's colours are spread over the banks: {used:?}");
        // Best colours in banks show the picture better than the page's own colours held to the banks.
        let best = error(&page, &photo(200, 150), &indices.iter().map(|&i| palette.get(i)).collect::<Vec<_>>());
        let (page, kept, _) = converted("mega-drive-320", Colours::Keep, dither);
        let keep = error(&page, &photo(200, 150), &kept.iter().map(|&i| page.palette.get(i)).collect::<Vec<_>>());
        assert!(best < keep, "{dither:?}: {best} against {keep}");
    }
}

#[test]
fn every_banked_machine_converts_within_its_banks() {
    for id in ["nes", "nes-sprites", "gbc", "gbc-sprites", "sms", "game-gear", "mega-drive-256", "snes-mode1", "arcade-16-320x224"] {
        for colours in [Colours::Best, Colours::Keep] {
            let (page, _, palette) = converted(id, colours, Dither::FloydSteinberg);
            // The NES's colours are always the 2C02's.
            if id.starts_with("nes")
                && let Some(p) = palette
            {
                assert!(p.colours.iter().all(|c| page.format.pool.contains(c)), "{id}");
            }
        }
    }
}

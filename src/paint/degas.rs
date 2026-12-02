//! Atari ST pictures in Paint: Degas and Degas Elite (`.pi1` to `.pi3`, and `.pc1` to `.pc3` packed) and NEOchrome
//! (`.neo`), opened on the ST's own formats (low, medium and high resolution) with their palettes and colour cycling
//! ranges kept, and Degas saved again, unpacked or packed.
//!
//! The reading of the screen's interleaved planes and of the packing is `pictures::atari_st`'s. Degas Elite's colour
//! cycling is four ranges at the end of the file (each a left and right colour, a direction and a delay); a picture
//! holding any is written with them.

use super::editor::new_page;
use super::flatten;
use super::format;
use super::page::{Page, Surface};
use super::palette::{Range, Rgb};
use crate::i18n::tr;
use crate::pictures::atari_st::{be16, interleaved, palette, unpack_degas};

const SCREEN: usize = 32000;

/// The ST formats a picture can be saved as Degas from.
pub fn supports(id: &str) -> bool {
    matches!(id, "st-low" | "ste-low" | "st-medium" | "st-high")
}

/// Whether the bytes are a Degas, Degas Elite or NEOchrome picture, by the size and header (and the ending for the
/// packed ones).
pub fn looks_like(name: &str, bytes: &[u8]) -> bool {
    let ending = name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    if bytes.len() < 34 || bytes.starts_with(b"SP\0\0") {
        return false;
    }
    let first = be16(bytes, 0);
    match bytes.len() {
        32034 | 32066 => first <= 2,
        32128 => first == 0 && be16(bytes, 2) <= 2,
        _ => matches!(ending.as_str(), "pc1" | "pc2" | "pc3") && first & 0x8000 != 0 && first & 0x7FFF <= 2,
    }
}

/// Planes, width and height of a resolution word (0 low, 1 medium, 2 high).
fn mode(resolution: u16) -> (usize, usize, usize) {
    match resolution {
        0 => (4, 320, 200),
        1 => (2, 640, 200),
        _ => (1, 640, 400),
    }
}

/// A picture file as a page: the preset of its resolution (an STE one when the palette uses the fourth bit), the
/// palette as the file has it, and the cycling ranges.
pub fn load(name: &str, bytes: &[u8]) -> Result<Page, String> {
    if !looks_like(name, bytes) {
        return Err(tr("This isn't an Atari ST picture Limoniter knows.").to_string());
    }
    let neo = bytes.len() == 32128;
    let packed = !neo && bytes.len() != 32034 && bytes.len() != 32066;
    let (resolution, palette_at) = if neo { (be16(bytes, 2), 4) } else { (be16(bytes, 0) & 3, 2) };
    let (planes, width, height) = mode(resolution);
    let (colours, ste) = palette(&bytes[palette_at..palette_at + 32]);
    let (screen, cycling_at) = if neo {
        (bytes[128..128 + SCREEN].to_vec(), None)
    } else if packed {
        let (screen, used, _) = unpack_degas(&bytes[34..], width, height, planes);
        (screen, (bytes.len() >= 34 + used + 32).then_some(bytes.len() - 32))
    } else {
        (bytes[34..34 + SCREEN].to_vec(), (bytes.len() == 32066).then_some(34 + SCREEN))
    };
    let id = match (planes, ste) {
        (1, _) => "st-high",
        (2, _) => "st-medium",
        (_, true) => "ste-low",
        _ => "st-low",
    };
    let mut page = new_page(format::preset(id).ok_or_else(|| id.to_string())?);
    if planes > 1 {
        page.palette.colours = colours[..1 << planes].to_vec();
    }
    page.layers[0].surface = Surface::Indexed(interleaved(&screen, width, height, planes));
    page.layers[0].mask.fill(255);
    if planes > 1 {
        if let Some(at) = cycling_at {
            for i in 0..4 {
                let word = |table: usize| be16(bytes, at + table * 8 + i * 2);
                let (left, right, direction, delay) = (word(0), word(1), word(2), word(3));
                let sixtieths = 128 - i32::from(delay as i16);
                if direction != 1 && sixtieths > 0 && left < 16 && right < 16 && left != right {
                    page.palette.ranges.push(Range { low: left.min(right) as u8, high: left.max(right) as u8, rate: (16384 / sixtieths).clamp(1, 16384) as u16, reverse: direction == 0, active: true });
                }
            }
        }
        if neo {
            let (limits, speed) = (be16(bytes, 48), be16(bytes, 50));
            let vblanks = i32::from(speed & 0xFF);
            if limits & 0x8000 != 0 && vblanks > 0 && limits >> 4 & 15 != limits & 15 {
                let (a, b) = ((limits >> 4 & 15) as u8, (limits & 15) as u8);
                page.palette.ranges.push(Range { low: a.min(b), high: a.max(b), rate: (16384 / vblanks).clamp(1, 16384) as u16, reverse: speed & 0x8000 != 0, active: true });
            }
        }
    }
    Ok(page)
}

/// A colour as the ST's palette word keeps it: three bits a level, or four on an STE (the fourth bit rotated to the
/// top of each nibble).
fn word_of(c: Rgb, ste: bool) -> u16 {
    let level = |v: u8| -> u16 {
        if ste {
            let n = (u16::from(v) + 8) / 17;
            (n >> 1) | (n & 1) << 3
        } else {
            (u16::from(v) * 7 + 127) / 255
        }
    };
    level(c[0]) << 8 | level(c[1]) << 4 | level(c[2])
}

/// The screen's 32000 bytes: for each 16 pixels, a word of every plane in turn.
fn screen_of(index: &[u8], width: usize, height: usize, planes: usize) -> Vec<u8> {
    let mut screen = vec![0u8; SCREEN];
    for y in 0..height {
        for group in 0..width / 16 {
            let at = y * (width * planes / 8) + group * planes * 2;
            for plane in 0..planes {
                let mut word = 0u16;
                for i in 0..16 {
                    if index[y * width + group * 16 + i] >> plane & 1 != 0 {
                        word |= 0x8000 >> i;
                    }
                }
                screen[at + plane * 2..at + plane * 2 + 2].copy_from_slice(&word.to_be_bytes());
            }
        }
    }
    screen
}

/// PackBits: runs of three or more as a repeat, anything else as literal bytes (up to 128 together).
pub fn pack_bits(data: &[u8], out: &mut Vec<u8>) {
    let run_at = |i: usize| data[i..].iter().take_while(|&&b| b == data[i]).count();
    let mut i = 0;
    while i < data.len() {
        let run = run_at(i).min(128);
        if run >= 3 {
            out.push((1 - run as i32) as i8 as u8);
            out.push(data[i]);
            i += run;
        } else {
            let mut end = i + 1;
            while end < data.len() && end - i < 128 && !(run_at(end) >= 3) {
                end += 1;
            }
            out.push((end - i - 1) as u8);
            out.extend_from_slice(&data[i..end]);
            i = end;
        }
    }
}

/// The picture as a Degas file, packed (`.pc1` to `.pc3`) or not (`.pi1` to `.pi3`), with Degas Elite's four cycling
/// ranges after it when the picture has any (always, when packed).
pub fn degas_bytes(page: &Page, packed: bool) -> Result<Vec<u8>, String> {
    let (resolution, ste) = match page.format.id {
        "st-low" => (0u16, false),
        "ste-low" => (0, true),
        "st-medium" => (1, false),
        "st-high" => (2, true),
        _ => return Err(tr("A Degas picture is made from an Atari ST picture in low, medium or high resolution.").to_string()),
    };
    let (planes, width, height) = mode(resolution);
    let index = flatten::flatten(page).index;
    let screen = screen_of(&index, width, height, planes);
    let mut out = (resolution | if packed { 0x8000 } else { 0 }).to_be_bytes().to_vec();
    let mut words = [0u16; 16];
    if planes == 1 {
        words[0] = 0x0FFF;
    } else {
        for (w, c) in words.iter_mut().zip(&page.palette.colours) {
            *w = word_of(*c, ste);
        }
    }
    words.iter().for_each(|w| out.extend(w.to_be_bytes()));
    if packed {
        let row = width / 8;
        for y in 0..height {
            for plane in 0..planes {
                let line: Vec<u8> = (0..row).map(|byte| screen[y * row * planes + (byte / 2) * planes * 2 + plane * 2 + byte % 2]).collect();
                pack_bits(&line, &mut out);
            }
        }
    } else {
        out.extend(&screen);
    }
    let ranges: Vec<&Range> = page.palette.ranges.iter().filter(|r| r.high > r.low && r.high < 16).take(4).collect();
    if packed || (!ranges.is_empty() && planes > 1) {
        let mut table = [[0u16; 4]; 4];
        for i in 0..4 {
            match ranges.get(i).filter(|_| planes > 1) {
                Some(r) => {
                    let sixtieths = (16384 / i32::from(r.rate.max(1))).clamp(1, 128);
                    let direction = if !r.active { 1 } else if r.reverse { 0 } else { 2 };
                    table[0][i] = u16::from(r.low);
                    table[1][i] = u16::from(r.high);
                    table[2][i] = direction;
                    table[3][i] = (128 - sixtieths) as u16;
                }
                None => table[2][i] = 1,
            }
        }
        for t in table {
            t.iter().for_each(|w| out.extend(w.to_be_bytes()));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(id: &str, ranges: bool) -> Page {
        let mut page = new_page(format::preset(id).unwrap());
        let n = page.palette.len();
        let (w, h) = (page.width, page.height);
        // Long runs and busy parts, so both kinds of PackBits command are used.
        page.layers[0].surface = Surface::Indexed((0..w * h).map(|i| if (i / w) % 7 < 3 { 1 } else { ((i * 5 + i / w) % n) as u8 }).collect());
        if n > 2 {
            // Colours of three bits a level, as the ST has them.
            let level = |n: usize| ((n % 8 * 255 + 3) / 7) as u8;
            page.palette.colours = (0..n).map(|i| [level(i), level(i / 2), level(i * 3)]).collect();
        }
        if ranges {
            page.palette.ranges = vec![Range { low: 2, high: 5, rate: 4096, reverse: true, active: true }, Range { low: 8, high: 12, rate: 8192, reverse: false, active: true }];
        }
        page
    }

    #[test]
    fn every_resolution_round_trips_unpacked_and_packed_with_its_palette() {
        for id in ["st-low", "st-medium", "st-high"] {
            let page = picture(id, false);
            let plain = degas_bytes(&page, false).unwrap();
            assert_eq!(plain.len(), 32034, "{id}");
            let packed = degas_bytes(&page, true).unwrap();
            assert!(packed.len() < plain.len(), "{id}: packing makes it smaller");
            for (name, bytes) in [("a.pi1", &plain), ("a.pc1", &packed)] {
                assert!(looks_like(name, bytes), "{id} {name}");
                let back = load(name, bytes).unwrap();
                assert_eq!(back.format.id, id);
                assert_eq!(flatten::flatten(&back).index, flatten::flatten(&page).index, "{id} {name}");
                if id != "st-high" {
                    assert_eq!(back.palette.colours, page.palette.colours, "{id} {name}");
                }
            }
        }
    }

    #[test]
    fn packed_equals_unpacked_when_read() {
        let page = picture("st-low", true);
        let a = load("a.pi1", &degas_bytes(&page, false).unwrap()).unwrap();
        let b = load("a.pc1", &degas_bytes(&page, true).unwrap()).unwrap();
        assert_eq!(a.layers[0].surface, b.layers[0].surface);
        assert_eq!(a.palette.colours, b.palette.colours);
        assert_eq!(a.palette.ranges, b.palette.ranges);
    }

    #[test]
    fn cycling_ranges_are_kept_in_degas_elites_block() {
        let page = picture("st-low", true);
        let bytes = degas_bytes(&page, false).unwrap();
        assert_eq!(bytes.len(), 32066, "the Elite block follows the screen");
        let back = load("a.pi1", &bytes).unwrap();
        assert_eq!(back.palette.ranges.len(), 2);
        assert_eq!((back.palette.ranges[0].low, back.palette.ranges[0].high, back.palette.ranges[0].reverse), (2, 5, true));
        assert_eq!((back.palette.ranges[1].low, back.palette.ranges[1].high, back.palette.ranges[1].reverse), (8, 12, false));
        // 4096 is 4 sixtieths of a second a step; the delay is 128 less that.
        assert_eq!(be16(&bytes, 34 + SCREEN + 24), 128 - 4);
        assert!((i32::from(back.palette.ranges[0].rate) - 4096).abs() < 200);
    }

    #[test]
    fn an_ste_palette_keeps_its_fourth_bit_and_st_pictures_use_three() {
        let mut page = picture("ste-low", false);
        page.palette.colours[1] = [17, 34, 238];
        let back = load("a.pi1", &degas_bytes(&page, false).unwrap()).unwrap();
        assert_eq!(back.format.id, "ste-low");
        assert_eq!(back.palette.colours[1], [17, 34, 238]);
        let st = picture("st-low", false);
        assert_eq!(load("a.pi1", &degas_bytes(&st, false).unwrap()).unwrap().format.id, "st-low");
    }

    #[test]
    fn a_neochrome_picture_opens_with_its_cycling() {
        let mut bytes = vec![0u8; 128 + SCREEN];
        bytes[3] = 0;
        bytes[4..6].copy_from_slice(&0x0700u16.to_be_bytes());
        bytes[48..50].copy_from_slice(&(0x8000u16 | 3 << 4 | 6).to_be_bytes());
        bytes[50..52].copy_from_slice(&0x8004u16.to_be_bytes());
        assert!(looks_like("a.neo", &bytes));
        let page = load("a.neo", &bytes).unwrap();
        assert_eq!(page.palette.colours[0], [255, 0, 0]);
        assert_eq!(page.palette.ranges, vec![Range { low: 3, high: 6, rate: 4096, reverse: true, active: true }]);
    }

    #[test]
    fn other_pictures_and_machines_are_refused() {
        assert!(degas_bytes(&new_page(format::preset("amiga-lores-pal").unwrap()), false).is_err());
        assert!(!looks_like("a.pi1", &[0u8; 100]));
        assert!(!looks_like("a.pc1", b"SP\0\0 rest of a spectrum picture that is long enough to count"));
    }

    #[test]
    fn pack_bits_runs_and_literals_unpack_as_the_reader_does() {
        let data: Vec<u8> = [vec![7u8; 200], vec![1, 2, 3, 4, 5], vec![9, 9], vec![0; 3]].concat();
        let mut out = Vec::new();
        pack_bits(&data, &mut out);
        let mut back = Vec::new();
        let mut at = 0;
        while at < out.len() {
            let n = out[at] as i8;
            at += 1;
            if n >= 0 {
                back.extend_from_slice(&out[at..at + n as usize + 1]);
                at += n as usize + 1;
            } else {
                back.extend(std::iter::repeat_n(out[at], (1 - i16::from(n)) as usize));
                at += 1;
            }
        }
        assert_eq!(back, data);
    }
}

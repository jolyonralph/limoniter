//! How each machine builds a picture from its memory (bitplanes, chunky bytes, cells with attributes), as a short
//! heading and a sentence or two for the New picture box to show beside a preset.

use super::format::{Format, Kind};
use crate::i18n::{tf, tr};

/// The heading and the explanation of how a format's pixels are made.
pub fn how_made(f: &Format) -> (String, String) {
    if f.group.starts_with("Amiga") { amiga(f) } else { other(f) }
}

fn amiga(f: &Format) -> (String, String) {
    let planes = usize::from(f.planes);
    let stored = "The planes are separate blocks of memory, and IFF ILBM files store them interleaved line by line.";
    match f.kind {
        Kind::HalfBright => (
            tf!("Pixels: planar, {planes} bitplanes (Extra Halfbrite)"),
            format!("{} {}", tr("The first five planes pick one of 32 colours, and the sixth, where it is set, halves that colour's brightness."), tr(stored)),
        ),
        Kind::Ham6 => (
            tf!("Hold-and-modify: {planes} bitplanes (HAM6)"),
            format!("{} {}", tr("Each pixel picks one of 16 colours, or holds the colour to its left and changes only its red, green or blue to a new 4-bit value."), tr(stored)),
        ),
        Kind::Ham8 => (
            tf!("Hold-and-modify: {planes} bitplanes (HAM8)"),
            format!("{} {}", tr("Each pixel picks one of 64 colours, or holds the colour to its left and changes only its red, green or blue to a new 6-bit value."), tr(stored)),
        ),
        Kind::Ham10 => (
            tf!("Hold-and-modify: {planes} bitplanes (HAM10)"),
            format!("{} {}", tr("Each pixel picks one of 256 colours, or holds the colour to its left and changes only its red, green or blue to any of 256 levels."), tr(stored)),
        ),
        Kind::TrueColour if f.group == "Amiga AAA" && f.depth == 5 => (tr("Pixels: chunky, 16 bits each").to_string(), tr("Each pixel is a word with five bits each of red, green and blue. The layers keep the colours as you paint them, and the picture shows and saves the nearest AAA has.").to_string()),
        Kind::TrueColour if f.group == "Amiga AAA" => (tr("Pixels: chunky, 24 bits each").to_string(), tr("Each pixel has its own red, green and blue, and AAA reads the three from a byte plane each. IFF ILBM files store it as 24 planes.").to_string()),
        Kind::Indexed if f.id.starts_with("amiga-aaa-sprite") => (tr("Sprite: 15 colours + transparent").to_string(), tr("AAA joins a pair of sprites of two planes each for 15 colours, and each can be 32, 64 or 128 pixels wide and any height.").to_string()),
        Kind::Indexed if f.id == "amiga-aaa-packlut" => (tr("Pixels: PackLut, 32 bits for 4\u{D7}4").to_string(), tr("Each block of 4\u{D7}4 pixels has two palette numbers and a mask that says which of them each pixel is. It takes a quarter of the memory of a byte a pixel, for film from a disk or a CD.").to_string()),
        Kind::Indexed if f.group == "Amiga AAA" && planes == 4 => (tr("Pixels: 2 per byte (4-bit chunky)").to_string(), tr("Each byte holds two 4-bit pixels, a number from the 16 colours of the palette.").to_string()),
        Kind::Indexed if f.group == "Amiga AAA" => (tr("Pixels: chunky, a byte each").to_string(), tr("Each pixel is one byte of memory, its palette number. IFF ILBM files store it as eight planes.").to_string()),
        _ => {
            let heading = if planes == 1 { tr("Pixels: planar, 1 bitplane").to_string() } else { tf!("Pixels: planar, {planes} bitplanes") };
            (heading, format!("{} {}", tr("Each bitplane holds one bit of every pixel's colour number."), tr(stored)))
        }
    }
}

fn other(f: &Format) -> (String, String) {
    let id = f.id;
    if f.kind == Kind::TrueColour {
        return (tr("Pixels: 32 bits each (red, green, blue, alpha)").to_string(), tr("Each pixel has its own red, green and blue, and an alpha that says how solid it is, as in a PNG. Save it as a PNG, or use Export icon set.").to_string());
    }
    if let Some(rule) = f.cells {
        let (w, h) = (rule.width, rule.height);
        return match id {
            "c64-hires" => (tr("Pixels: one bitplane plus screen RAM colours").to_string(), tr("The bitmap says foreground or background for each pixel, and each 8\u{D7}8 cell takes its two colours from one byte of screen RAM.").to_string()),
            "c64-multicolour" => (tr("Pixels: 2 bits each, 4 per byte, plus colour RAM").to_string(), tr("Each pixel is a pair of bits that picks the background, one of two colours from the cell's screen RAM byte, or one from colour RAM. Pixels are twice as wide, so a cell is 4 across.").to_string()),
            "c64-sprite-multicolour" => (tr("Sprite: 12 pixels wide, 3 colours + transparent").to_string(), tr("Each line is 3 bytes of 2-bit pixels, drawn double width. Three values pick colours (two shared by every sprite, one of its own), and the fourth shows what is behind.").to_string()),
            "msx-screen2" => (tr("Pixels: one bitplane plus a colour table").to_string(), tr("The pattern says foreground or background for each pixel, and a colour table byte gives each 8\u{D7}1 strip of eight pixels its two colours.").to_string()),
            _ => (tr("Pixels: one bitplane plus attributes").to_string(), tf!("The bitmap says ink or paper for each pixel, and each {w}\u{D7}{h} cell has an attribute byte with its ink, paper, BRIGHT and FLASH.")),
        };
    }
    match id {
        "pc-hercules-green" | "pc-hercules-amber" | "pc-hercules-white" | "pc-cga-640" | "pc-olivetti-m24" | "pc-mcga-640" | "pc-vga-11h" => (tr("Pixels: 1 bit each, 8 per byte").to_string(), tr("Each byte holds eight pixels, the leftmost in the top bit; a set bit shows the card's one colour on the black. The card's lines are spread over several banks of memory.").to_string()),
        "pc-cga-composite" => (tr("Pixels: 1 bit each, shown in artifact colours").to_string(), tr("The picture is one bit a pixel, but an NTSC composite monitor turns every four pixels into one of 16 colours. The Mode menu's artifact colour chooses which four-pixel pattern the second colour writes.").to_string()),
        "pc-ega-mono" => (tr("Pixels: 2 bitplanes (monochrome EGA)").to_string(), tr("One plane says lit or not and the other intensity, giving black, normal, blinking and intense; blinking is shown as normal.").to_string()),
        "pc-hercules-incolor" | "pc-vga-12h" => (tr("Pixels: planar, 4 bitplanes").to_string(), tr("Each bitplane holds one bit of every pixel's colour number. The 16 colours are each picked from a larger set: 64 on the InColor, 262,144 on VGA.").to_string()),
        "pc-tandy-160" | "pc-tandy-320" | "pc-cga-160" => (tr("Pixels: 2 per byte (4-bit chunky)").to_string(), tr("Each byte holds two 4-bit pixels, a number from the 16 colours of the card's palette, in banks of lines.").to_string()),
        "pc-cga-0-low" | "pc-cga-0-high" | "pc-cga-1-low" | "pc-cga-1-high" | "pc-cga-5-low" | "pc-cga-5-high" => (tr("Pixels: 4 per byte (2-bit chunky)").to_string(), tr("Each byte holds four 2-bit pixels, with the even and odd lines in separate halves of memory. The palette is one of the card's fixed sets, with a free background.").to_string()),
        "pc-ega-320" | "pc-ega-640" => (tr("Pixels: planar, 4 bitplanes (EGA)").to_string(), tr("Each bitplane holds one bit of every pixel's colour number, and the four planes share the same addresses, which the card switches between. The 16 colours are each picked from 64.").to_string()),
        "pc-vga-modex" => (tr("Pixels: a byte each, spread over 4 planes").to_string(), tr("Mode X keeps VGA's byte-a-pixel colour but deals the pixels out to four planes, each holding every fourth pixel along a line. That fits more than 64 KB and copies fast.").to_string()),
        "pc-vga-13h" => (tr("Pixels: chunky, a byte each").to_string(), tr("Mode 13h is one byte of memory for each pixel, a palette number, from left to right and top to bottom. It's the simplest way a PC can show 256 colours.").to_string()),
        "next-layer2-640" => (tr("Pixels: 2 per byte (4-bit chunky)").to_string(), tr("Layer 2 in this mode keeps two pixels in each byte, a 4-bit palette number each, in rows from top to bottom.").to_string()),
        "next-sprite" => (tr("Sprite: 16 pixels wide, 256 colours + transparent").to_string(), tr("A sprite is 16\u{D7}16 pixels, a byte each, and one palette number is clear so the screen shows through.").to_string()),
        "next-layer2-256" | "next-layer2-320" | "next-lores" => (tr("Pixels: chunky, a byte each").to_string(), tr("The Next's 8-bit chunky Layer 2 keeps one byte for each pixel, its palette number, so there are no planes or cells to clash.").to_string()),
        "cpc-mode0" => (tr("Pixels: 2 per byte (4-bit)").to_string(), tr("A byte holds the bits of two pixels shuffled together, and the screen mode says how many pixels a byte holds. A pixel's number picks a pen, and each pen is set to one of 27 colours.").to_string()),
        "cpc-mode1" => (tr("Pixels: 4 per byte (2-bit)").to_string(), tr("A byte holds the bits of four pixels shuffled together, and the screen mode says how many pixels a byte holds. A pixel's number picks a pen, and each pen is set to one of 27 colours.").to_string()),
        "bbc-mode2" => (tr("Pixels: 2 per byte (4-bit)").to_string(), tr("A byte holds the bits of two pixels shuffled together, and the screen mode says how many pixels a byte holds. A pixel's number picks a logical colour, set to one of the BBC's 8.").to_string()),
        "bbc-mode1" | "bbc-mode5" => (tr("Pixels: 4 per byte (2-bit)").to_string(), tr("A byte holds the bits of four pixels shuffled together, and the screen mode says how many pixels a byte holds. A pixel's number picks a logical colour, set to one of the BBC's 8.").to_string()),
        "atari8-gr7" | "atari8-gr15" => (tr("Pixels: 4 per byte (2-bit chunky)").to_string(), tr("Each byte holds four 2-bit pixels, and a pixel's number picks one of four colour registers, each set from 128 colours.").to_string()),
        "st-low" | "ste-low" | "st-medium" | "st-high" | "falcon-256" => {
            let words = usize::from(f.planes);
            let heading = tf!("Pixels: interleaved bitplanes, {words} words per 16 pixels (Atari ST)");
            (heading, tr("For every 16 pixels the screen holds one word for each plane in turn, and a pixel's colour number is gathered from the same bit of each of those words.").to_string())
        }
        id if id.starts_with("arcade-") => (tr("Pixels: chunky, a byte each").to_string(), tr("Each pixel is one byte of 8-bit colour: 3 bits of red, 3 of green and 2 of blue. Colour 0 is clear, for sprites.").to_string()),
        _ => (tr("Pixels: chunky, a byte each").to_string(), tr("Each pixel is one byte of memory, its palette number.").to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_says_how_it_is_made() {
        for f in Format::presets() {
            let (head, text) = how_made(&f);
            assert!(!head.is_empty() && !text.is_empty(), "{}", f.id);
            assert!(!head.contains('{') && !text.contains('{'), "{}: {head} {text}", f.id);
            if f.cells.is_none() {
                // Every sentence is short: one or two.
                assert!(text.matches(". ").count() <= 1, "{}: {text}", f.id);
            }
        }
    }

    #[test]
    fn the_spectrum_is_a_bitplane_plus_attributes() {
        let (head, text) = how_made(&Format::presets().into_iter().find(|f| f.id == "zx-spectrum").unwrap());
        assert_eq!(head, "Pixels: one bitplane plus attributes");
        assert!(text.contains("ink or paper") && text.contains("8\u{D7}8") && text.contains("FLASH"));
    }

    #[test]
    fn the_amiga_and_the_st_say_what_their_planes_are() {
        let by = |id: &str| how_made(&Format::presets().into_iter().find(|f| f.id == id).unwrap());
        assert_eq!(by("amiga-lores-pal").0, "Pixels: planar, 5 bitplanes");
        assert!(by("amiga-lores-pal").1.contains("interleaved line by line"));
        assert_eq!(by("amiga-ham6").0, "Hold-and-modify: 6 bitplanes (HAM6)");
        assert_eq!(by("st-low").0, "Pixels: interleaved bitplanes, 4 words per 16 pixels (Atari ST)");
        assert_eq!(by("pc-vga-13h").0, "Pixels: chunky, a byte each");
    }
}

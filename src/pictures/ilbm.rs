//! Amiga IFF pictures: ILBM ("InterLeaved BitMap") and PBM, from Electronic Arts' "EA IFF 85" and "ILBM IFF
//! Interleaved Bitmap" documents (1985-86) and Commodore's additions to them (CAMG, HAM8, deep ILBMs).
//!
//! A FORM holds chunks, each a four-letter name, a big-endian length, and its data padded to an even length:
//! - BMHD: the size, the number of bit planes, whether there's a mask plane, the compression, and the pixel's shape.
//! - CMAP: the palette, as red, green, blue bytes.
//! - CAMG: the Amiga display mode: HAM (hold and modify), EHB (extra half-brite), hires, interlace.
//! - BODY: the pixels: for each row, a row of each plane in turn (and the mask's), each a whole number of 16-bit
//!   words; or in a PBM, a byte a pixel. Compression 1 is ByteRun1 (PackBits).
//! - CRNG (Deluxe Paint), CCRT (Graphicraft) and DRNG (Deluxe Paint IV): colour cycling, ranges of the palette
//!   rotated as the picture shows, which the preview can play.
//! - ANNO, AUTH, NAME, "(c) " and the rest are only read to describe the picture.
//!
//! The reading itself, and the writing, are in `paint::ilbm`, which keeps the palette indexes and every chunk; this
//! turns what it reads into the picture the viewer shows, with notes about the file.

use super::Picture;
use crate::paint::ilbm::{CAMG_HIRES, CAMG_LACE, CAMG_SUPERHIRES, Ilbm, Mode, Pixels, render};

pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..4] == b"FORM" && matches!(&bytes[8..12], b"ILBM" | b"PBM ")
}

/// A part of the palette that cycles.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Range {
    low: usize,
    high: usize,
    steps_per_second: f32,
    /// Colours move down the range rather than up it.
    reverse: bool,
}

/// A picture whose palette cycles: its pixels' values and palette kept, to draw it at any moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Cycling {
    width: usize,
    values: Vec<u8>,
    palette: Vec<[u8; 3]>,
    mode: Mode,
    ranges: Vec<Range>,
}

impl Cycling {
    /// The picture this many seconds into cycling, into `rgba`. Each range steps on at its own speed: forward moves
    /// each colour one place up the range, the top one coming round to the bottom, as Deluxe Paint does.
    pub fn frame(&self, seconds: f64, rgba: &mut [u8]) {
        let mut palette = self.palette.clone();
        for range in &self.ranges {
            if palette.len() <= range.high {
                palette.resize(range.high + 1, [0, 0, 0]);
            }
            let length = range.high - range.low + 1;
            let steps = (seconds * f64::from(range.steps_per_second)) as usize % length;
            let part = &mut palette[range.low..=range.high];
            if range.reverse {
                part.rotate_left(steps);
            } else {
                part.rotate_right(steps);
            }
        }
        render(&self.values, &palette, self.mode, self.width, rgba);
    }

    /// Cycling for a picture of palette colours alone, from other formats' ranges: (lowest colour, highest, steps a
    /// second, backwards). Ranges that couldn't cycle are left out; None if none are left.
    pub(super) fn plain(width: usize, values: Vec<u8>, palette: Vec<[u8; 3]>, ranges: &[(usize, usize, f32, bool)]) -> Option<Box<Self>> {
        let ranges: Vec<Range> = ranges.iter().filter(|r| r.1 > r.0 && r.2 > 0.0).map(|&(low, high, steps_per_second, reverse)| Range { low, high, steps_per_second, reverse }).collect();
        (!ranges.is_empty()).then(|| Box::new(Self { width, values, palette, mode: Mode::Plain, ranges }))
    }

    /// How many ranges cycle.
    pub fn ranges(&self) -> usize {
        self.ranges.len()
    }

    /// The fastest range's steps a second, to know how often the picture changes.
    pub fn fastest(&self) -> f32 {
        self.ranges.iter().map(|r| r.steps_per_second).fold(0.0, f32::max)
    }
}

pub fn decode(bytes: &[u8]) -> Result<Picture, String> {
    if !looks_like(bytes) {
        return Err(crate::i18n::tr("This isn't an IFF ILBM picture.").into());
    }
    let ilbm = Ilbm::read(bytes)?;
    let header = &ilbm.header;
    let (width, height) = (ilbm.width(), ilbm.height());
    let pixels = ilbm.pixels.as_ref().ok_or(crate::i18n::tr("This IFF picture has no pixels (no BODY chunk); it may hold a palette or settings alone."))?;
    let camg = ilbm.camg.unwrap_or(0);
    let planes = usize::from(header.planes);
    let (ham, ehb, chunky) = (ilbm.is_ham(), ilbm.is_ehb(), ilbm.chunky);
    let colours = 1usize << planes.min(8);
    let palette = ilbm.palette();
    let mode = ilbm.mode();
    let mut picture = Picture::new(width, height);
    let (cycle_ranges, range_chunks) = ilbm.cycling_ranges();
    match pixels {
        Pixels::Deep(colours) => {
            for (i, &c) in colours.iter().enumerate() {
                picture.set(i % width, i / width, c);
            }
        }
        Pixels::Ham10(_) => {
            for (i, c) in ilbm.colours().unwrap_or_default().into_iter().enumerate() {
                picture.set(i % width, i / width, c);
            }
        }
        Pixels::Indexed(values) => {
            render(values, &palette, mode, width, &mut picture.rgba);
            let ranges: Vec<Range> = cycle_ranges.iter().map(|&(low, high, steps_per_second, reverse)| Range { low, high, steps_per_second, reverse }).collect();
            if !ranges.is_empty() {
                picture.cycling = Some(Box::new(Cycling { width, values: values.clone(), palette: palette.clone(), mode, ranges }));
            }
        }
    }
    let running = cycle_ranges.len();
    picture.aspect = ilbm.aspect();

    picture.note("Size", format!("{width}\u{D7}{height}"));
    let kind = if chunky {
        crate::i18n::tr("PBM, 256 colours, a byte a pixel").to_string()
    } else if planes >= 24 {
        crate::i18n::tf!("{planes}-bit colour (deep ILBM)")
    } else if ham {
        crate::i18n::tf!("HAM{planes} (hold and modify)")
    } else if ehb {
        crate::i18n::tr("64 colours, extra half-brite").to_string()
    } else {
        if planes == 1 { crate::i18n::tf!("{colours} colours, 1 bit plane") } else { crate::i18n::tf!("{colours} colours, {planes} bit planes") }
    };
    picture.note("Colours", kind);
    let mut shown = Vec::new();
    if camg & CAMG_SUPERHIRES != 0 {
        shown.push("super-hires");
    } else if camg & CAMG_HIRES != 0 {
        shown.push("hires");
    } else if camg != 0 {
        shown.push("lores");
    }
    if camg & CAMG_LACE != 0 {
        shown.push("interlaced");
    }
    if !shown.is_empty() {
        picture.note("Screen mode", shown.join(", "));
    }
    picture.note(
        "Packing",
        match header.compression {
            0 => "None",
            _ => "ByteRun1",
        },
    );
    match header.masking {
        1 => picture.note("Mask", "A mask plane, not used here"),
        2 => picture.note("Mask", crate::i18n::tf!("Colour {} is see-through, shown as itself here", header.transparent)),
        3 => picture.note("Mask", "Lasso"),
        _ => {}
    }
    if ilbm.shifted {
        picture.note("Palette", "4 bits a level (OCS), widened");
    }
    if range_chunks > 0 {
        picture.note("Colour cycling", if running > 0 { crate::i18n::tf!("{running} of {range_chunks} range(s) on; play it to see them cycle") } else { crate::i18n::tf!("{range_chunks} range(s), all off") });
    }
    let unread: Vec<String> = ilbm.items.iter().filter_map(|i| match i {
        crate::paint::ilbm::Item::Raw(c) if matches!(&c.id, b"PCHG" | b"CTBL" | b"BEAM") => Some(String::from_utf8_lossy(&c.id).trim().to_string()),
        _ => None,
    }).collect();
    if !unread.is_empty() {
        picture.note("Not shown", crate::i18n::tf!("{} (palette changes down the screen), so colours may be off", unread.join(", ")));
    }
    for item in &ilbm.items {
        let crate::paint::ilbm::Item::Raw(c) = item else { continue };
        let label = match &c.id {
            b"ANNO" => "Note",
            b"AUTH" => "Author",
            b"NAME" => "Name",
            b"(c) " => "Copyright",
            b"FVER" => "Version",
            _ => continue,
        };
        let text: String = c.data.iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).collect();
        if !text.trim().is_empty() {
            picture.note(label, text.trim().to_string());
        }
    }
    if ilbm.short {
        picture.note("Damaged", "The pixel data ends early; the rest is shown black");
    }
    Ok(picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::ilbm::{CAMG_EHB, CAMG_HAM};

    fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(data);
        if data.len() & 1 == 1 {
            out.push(0);
        }
        out
    }

    fn form(kind: &[u8; 4], chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = kind.iter().copied().chain(chunks.iter().flatten().copied()).collect();
        let mut out = b"FORM".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    fn bmhd(width: u16, height: u16, planes: u8, masking: u8, compression: u8) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        data.extend([0, 0, 0, 0, planes, masking, compression, 0, 0, 0, 10, 11]);
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        chunk(b"BMHD", &data)
    }

    fn pixel(picture: &Picture, x: usize, y: usize) -> [u8; 3] {
        let at = (y * picture.width + x) * 4;
        [picture.rgba[at], picture.rgba[at + 1], picture.rgba[at + 2]]
    }

    #[test]
    fn planes_make_palette_colours_and_byterun1_unpacks() {
        // 2 planes, 16 pixels wide, 1 row: plane 0 = 1100..., plane 1 = 1010...
        let palette = chunk(b"CMAP", &[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
        // Packed: a literal of 2 bytes for each plane's row.
        let body = chunk(b"BODY", &[1, 0b1100_0000, 0, 1, 0b1010_0000, 0]);
        let picture = decode(&form(b"ILBM", &[bmhd(16, 1, 2, 0, 1), palette, body])).unwrap();
        assert_eq!(pixel(&picture, 0, 0), [0, 0, 255], "both planes: colour 3");
        assert_eq!(pixel(&picture, 1, 0), [255, 0, 0], "plane 0: colour 1");
        assert_eq!(pixel(&picture, 2, 0), [0, 255, 0], "plane 1: colour 2");
        assert_eq!(pixel(&picture, 3, 0), [0, 0, 0]);
        assert!((picture.aspect - 10.0 / 11.0).abs() < 0.001, "the shape BMHD gives");
    }

    #[test]
    fn a_repeat_run_and_a_mask_plane_are_passed_over_rightly() {
        let palette = chunk(b"CMAP", &[0, 0, 0, 0xF0, 0xF0, 0xF0]);
        // One plane plus a mask, 16 wide, 2 rows; the run -1 repeats 0xFF twice.
        let body = chunk(b"BODY", &[0xFF, 0xFF, 1, 0x12, 0x34, 1, 0, 0, 1, 0xAA, 0xAA]);
        let picture = decode(&form(b"ILBM", &[bmhd(16, 2, 1, 1, 1), palette, body])).unwrap();
        assert_eq!(pixel(&picture, 0, 0), [0xFF; 3], "the old 4-bit palette is widened");
        assert_eq!(pixel(&picture, 0, 1), [0, 0, 0], "row 2 starts after row 1's mask");
        assert_eq!(pixel(&picture, 1, 1), [0, 0, 0]);
        assert_eq!(pixel(&picture, 7, 1), [0, 0, 0]);
        assert!(picture.info.iter().any(|(label, _)| label == "Mask"));
    }

    #[test]
    fn ham6_holds_and_modifies() {
        // 6 planes, 16 wide: pixel 0 is palette colour 1; pixel 1 sets red to 15; pixel 2 sets green to 8.
        let mut planes = [[0u8; 2]; 6];
        planes[0][0] |= 0x80; // pixel 0: value 0b00_0001
        for plane in planes.iter_mut().take(4) {
            plane[0] |= 0x40; // pixel 1: data 15
        }
        planes[5][0] |= 0x40; // control 10: red
        planes[3][0] |= 0x20; // pixel 2: data 8
        planes[4][0] |= 0x20;
        planes[5][0] |= 0x20; // control 11: green
        let body: Vec<u8> = planes.iter().flatten().copied().collect();
        let mut palette = vec![0u8; 16 * 3];
        palette[3..6].copy_from_slice(&[0x12, 0x23, 0x34]);
        let picture = decode(&form(b"ILBM", &[bmhd(16, 1, 6, 0, 0), chunk(b"CMAP", &palette), chunk(b"CAMG", &CAMG_HAM.to_be_bytes()), chunk(b"BODY", &body)])).unwrap();
        assert_eq!(pixel(&picture, 0, 0), [0x12, 0x23, 0x34]);
        assert_eq!(pixel(&picture, 1, 0), [0xFF, 0x23, 0x34]);
        assert_eq!(pixel(&picture, 2, 0), [0xFF, 0x88, 0x34]);
        assert_eq!(pixel(&picture, 3, 0), [0, 0, 0], "control 00 with data 0: colour 0");
    }

    #[test]
    fn ehb_makes_the_half_bright_colours() {
        let mut palette = vec![0u8; 32 * 3];
        palette[3..6].copy_from_slice(&[200, 100, 50]);
        // Pixel 0 is colour 33: plane 0 and plane 5.
        let mut planes = [[0u8; 2]; 6];
        planes[0][0] = 0x80;
        planes[5][0] = 0x80;
        let body: Vec<u8> = planes.iter().flatten().copied().collect();
        let picture = decode(&form(b"ILBM", &[bmhd(16, 1, 6, 0, 0), chunk(b"CMAP", &palette), chunk(b"CAMG", &CAMG_EHB.to_be_bytes()), chunk(b"BODY", &body)])).unwrap();
        assert_eq!(pixel(&picture, 0, 0), [100, 50, 25]);
    }

    #[test]
    fn a_pbm_is_a_byte_a_pixel_with_even_rows() {
        let palette = chunk(b"CMAP", &[0, 0, 0, 9, 9, 9, 7, 7, 7]);
        // 3 wide, so each row has a pad byte.
        let body = chunk(b"BODY", &[1, 2, 0, 0, 2, 1, 1, 0]);
        let picture = decode(&form(b"PBM ", &[bmhd(3, 2, 8, 0, 0), palette, body])).unwrap();
        assert_eq!(pixel(&picture, 0, 0), [9; 3]);
        assert_eq!(pixel(&picture, 1, 0), [7; 3]);
        assert_eq!(pixel(&picture, 0, 1), [7; 3]);
    }

    #[test]
    fn its_text_is_described_and_a_short_body_says_so() {
        let picture = decode(&form(b"ILBM", &[bmhd(16, 4, 1, 0, 0), chunk(b"AUTH", b"Dan Silva"), chunk(b"BODY", &[0xFF, 0xFF])])).unwrap();
        assert!(picture.info.contains(&("Author".to_string(), "Dan Silva".to_string())));
        assert!(picture.info.iter().any(|(label, _)| label == "Damaged"));
        assert_eq!(pixel(&picture, 0, 0), [255; 3], "no palette: grey levels");
    }

    #[test]
    fn a_cycling_range_rotates_the_palette() {
        // Colours 1 to 3 cycle forward at 60 steps a second; pixels 0..3 are colours 0..3.
        let palette = chunk(b"CMAP", &[0, 0, 0, 10, 10, 10, 20, 20, 20, 30, 30, 30]);
        let mut crng = vec![0, 0];
        crng.extend(16384i16.to_be_bytes());
        crng.extend(1i16.to_be_bytes());
        crng.extend([1, 3]);
        let body = chunk(b"BODY", &[0b0101_0000, 0, 0b0011_0000, 0]);
        let picture = decode(&form(b"ILBM", &[bmhd(16, 1, 2, 0, 0), palette, chunk(b"CRNG", &crng), body])).unwrap();
        let cycling = picture.cycling.as_ref().expect("the range is on");
        let mut frame = picture.rgba.clone();
        let level = |frame: &[u8], x: usize| frame[x * 4];
        cycling.frame(0.0, &mut frame);
        assert_eq!(frame, picture.rgba, "at the start it's the picture as saved");
        cycling.frame(1.0 / 60.0 + 0.001, &mut frame);
        assert_eq!([level(&frame, 0), level(&frame, 1), level(&frame, 2), level(&frame, 3)], [0, 30, 10, 20], "one step: each colour up one, the top round to the bottom");
        assert!(picture.info.iter().any(|(label, value)| label == "Colour cycling" && value.starts_with("1 of 1")));
    }

    #[test]
    fn a_range_thats_off_isnt_played() {
        let mut crng = vec![0, 0];
        crng.extend(16384i16.to_be_bytes());
        crng.extend(0i16.to_be_bytes());
        crng.extend([0, 1]);
        let picture = decode(&form(b"ILBM", &[bmhd(16, 1, 1, 0, 0), chunk(b"CRNG", &crng), chunk(b"BODY", &[0, 0])])).unwrap();
        assert!(picture.cycling.is_none());
    }

    #[test]
    fn what_isnt_a_picture_is_refused() {
        assert!(decode(b"FORM\0\0\0\x04ILBM").is_err());
        assert!(!looks_like(b"FORM\0\0\0\x04SMUS"));
    }
}

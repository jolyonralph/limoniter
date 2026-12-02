//! Raw picture data out of Paint: the pixels of a page (or a rectangle of it) as bit planes, interleaved a row at a
//! time or one whole plane after another, as the Atari ST's words, or as chunky pixels of 8, 4, 2 or 1 bits; with an
//! optional mask plane for blitter objects, and the palette beside it in the forms Amiga programs want. The result
//! is a binary, or assembler source (`dc.b` and `dc.w`) that Limoniter's 68000 assembler turns into the same bytes.
//! There is no screen here: the Export box of Paint calls this.

use super::page::{Page, Rect};
use crate::amiga_planar::{Fetch, row_bytes, to_planes, word12};

/// How the pixels' bits are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A row of each plane in turn, then the next row (what the Amiga's blitter and ILBM use).
    Interleaved,
    /// Plane 0 whole, then plane 1, and so on.
    Consecutive,
    /// A pixel's value as 8, 4, 2 or 1 bits, the first pixel in the top bits.
    Chunky,
    /// The Atari ST's: for each 16 pixels, a word of each plane in turn.
    AtariSt,
}

impl Layout {
    pub const ALL: [Layout; 4] = [Layout::Interleaved, Layout::Consecutive, Layout::Chunky, Layout::AtariSt];

    pub fn name(self) -> &'static str {
        match self {
            Layout::Interleaved => "Interleaved bit planes",
            Layout::Consecutive => "Consecutive bit planes",
            Layout::Chunky => "Chunky pixels",
            Layout::AtariSt => "Atari ST word-interleaved planes",
        }
    }
}

/// What each row is rounded up to, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Padding {
    Byte,
    Word,
    /// AGA's 32-bit fetch.
    Long,
    /// AGA's 64-bit fetch.
    Quad,
}

impl Padding {
    pub const ALL: [Padding; 4] = [Padding::Byte, Padding::Word, Padding::Long, Padding::Quad];

    pub fn bytes(self) -> usize {
        match self {
            Padding::Byte => 1,
            Padding::Word => 2,
            Padding::Long => 4,
            Padding::Quad => 8,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Padding::Byte => "None (to a byte)",
            Padding::Word => "16 bits (a word)",
            Padding::Long => "32 bits (AGA fetch)",
            Padding::Quad => "64 bits (AGA fetch)",
        }
    }
}

/// Where a mask plane comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskFrom {
    /// Every pixel the layers have something solid on.
    Layers,
    /// Every pixel but those of this palette index.
    Transparent(u8),
}

/// Where the mask plane goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskAt {
    /// The whole mask plane after all the data.
    After,
    /// A row of mask after each row's planes, as a blitter object has it. (Only the interleaved layout has rows of
    /// planes to put it among; the others put it after.)
    Interleaved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteForm {
    None,
    /// $0RGB words, 4 bits a level (OCS).
    Amiga12,
    /// Two words a colour: the high nibbles of red, green and blue as $0RGB, then the low nibbles (LoadRGB32 and the
    /// copper's LOCT).
    Aga24,
    /// Red, green, blue bytes.
    Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Binary,
    Source,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub layout: Layout,
    /// How many planes (or, for chunky, nothing: see `bits`); None for as many as the palette needs.
    pub planes: Option<usize>,
    pub padding: Padding,
    /// Bits a pixel for chunky: 8, 4, 2 or 1.
    pub bits: u8,
    pub mask: Option<MaskFrom>,
    pub mask_at: MaskAt,
    /// The mask comes before the picture's data (before each row's planes, when it goes among them) rather than after.
    pub mask_before: bool,
    /// The mask is set where the picture is see-through, for machines that AND with the opposite sense.
    pub mask_inverted: bool,
    /// The index see-through pixels take in the data, for a mask taken from where the layers are solid.
    pub clear_as: u8,
    pub palette: PaletteForm,
    pub output: Output,
    /// The label at the start of source.
    pub label: String,
    /// The part of the page to take; None for all of it.
    pub rect: Option<Rect>,
}

impl Default for Options {
    fn default() -> Self {
        Options { layout: Layout::Interleaved, planes: None, padding: Padding::Word, bits: 8, mask: None, mask_at: MaskAt::After, mask_before: false, mask_inverted: false, clear_as: 0, palette: PaletteForm::None, output: Output::Binary, label: "picture".into(), rect: None }
    }
}

/// What was made, and its sizes for the Export box to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub width: usize,
    pub height: usize,
    /// Planes, or for chunky the bits a pixel.
    pub planes: usize,
    /// The picture's pixels (and mask, if it has one), as bytes.
    pub data: Vec<u8>,
    /// The palette in the form asked for; empty for none.
    pub palette: Vec<u8>,
    /// Bytes in a row of one plane (a row of pixels, for chunky; of all the planes' words, for the ST).
    pub row_bytes: usize,
    /// Bytes in one whole plane (for chunky, in the whole picture).
    pub plane_bytes: usize,
    /// Bytes of the mask plane, 0 with none.
    pub mask_bytes: usize,
    /// The assembler source, when that was asked for.
    pub source: Option<String>,
}

impl Exported {
    /// The bytes of the file to save: the source as text, or the data.
    pub fn file(&self) -> Vec<u8> {
        match &self.source {
            Some(text) => text.as_bytes().to_vec(),
            None => self.data.clone(),
        }
    }
}

/// How many planes the palette needs: 1 to 8.
pub fn default_planes(page: &Page) -> usize {
    let n = page.palette.len();
    (usize::BITS - n.saturating_sub(1).leading_zeros()).clamp(1, 8) as usize
}

/// Rows of `src_row` bytes made `dst_row` bytes each, cut or padded with zeros.
fn reshape(data: &[u8], src_row: usize, dst_row: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / src_row.max(1) * dst_row);
    for row in data.chunks(src_row.max(1)) {
        out.extend_from_slice(&row[..row.len().min(dst_row)]);
        out.resize(out.len() + dst_row.saturating_sub(row.len()), 0);
    }
    out
}

fn round_up(n: usize, to: usize) -> usize {
    n.div_ceil(to) * to
}

/// The picture's pixels as the options say.
pub fn export(page: &Page, options: &Options) -> Result<Exported, String> {
    if !page.is_indexed() {
        return Err(crate::i18n::tr("Bit planes and chunky pixels need a picture with a palette; HAM and true colour pictures don't have one.").into());
    }
    let area = options.rect.map_or(page.rect(), |r| r.intersect(page.rect()));
    if area.is_empty() {
        return Err(crate::i18n::tr("There is nothing in that rectangle to export.").into());
    }
    let (width, height) = (area.width() as usize, area.height() as usize);
    let flat = page.flatten();
    let mut values = Vec::with_capacity(width * height);
    let mut solid = Vec::with_capacity(width * height);
    for y in area.y0..area.y1 {
        for x in area.x0..area.x1 {
            let at = y as usize * page.width + x as usize;
            let seen = flat.alpha[at] >= 128;
            // With the mask taken from where the layers are solid, what is see-through is set to the index chosen for it.
            values.push(if options.mask == Some(MaskFrom::Layers) && !seen { options.clear_as } else { flat.index[at] });
            let set = match options.mask {
                Some(MaskFrom::Transparent(t)) => flat.index[at] != t,
                _ => seen,
            };
            solid.push(u8::from(set != options.mask_inverted));
        }
    }
    let pad = options.padding.bytes();
    let planes = options.planes.unwrap_or_else(|| default_planes(page)).clamp(1, 8);
    let word_row = row_bytes(width, Fetch::Words);
    let want_mask = options.mask.is_some();
    // Whole rows of the mask plane, padded as the planes are.
    let plane_row = round_up(width.div_ceil(8), pad);
    let mask_rows = || reshape(&to_planes(&solid, width, height, 1, true, Fetch::Words), word_row, plane_row);
    let (mut data, row, plane_bytes, planes_shown, mask_bytes);
    match options.layout {
        Layout::Interleaved | Layout::Consecutive => {
            let interleaved = options.layout == Layout::Interleaved;
            let rows = reshape(&to_planes(&values, width, height, planes, interleaved, Fetch::Words), word_row, plane_row);
            row = plane_row;
            plane_bytes = plane_row * height;
            planes_shown = planes;
            mask_bytes = if want_mask { plane_bytes } else { 0 };
            if want_mask && interleaved && options.mask_at == MaskAt::Interleaved {
                let mask = mask_rows();
                data = Vec::with_capacity(rows.len() + mask.len());
                for y in 0..height {
                    if options.mask_before {
                        data.extend_from_slice(&mask[y * row..(y + 1) * row]);
                    }
                    data.extend_from_slice(&rows[y * planes * row..(y + 1) * planes * row]);
                    if !options.mask_before {
                        data.extend_from_slice(&mask[y * row..(y + 1) * row]);
                    }
                }
            } else {
                data = rows;
                if want_mask {
                    attach(&mut data, mask_rows(), options.mask_before);
                }
            }
        }
        Layout::AtariSt => {
            let rows = to_planes(&values, width, height, planes, true, Fetch::Words);
            let groups = word_row / 2;
            row = groups * planes * 2;
            plane_bytes = word_row * height;
            planes_shown = planes;
            data = Vec::with_capacity(row * height);
            for y in 0..height {
                for g in 0..groups {
                    for p in 0..planes {
                        let at = (y * planes + p) * word_row + g * 2;
                        data.extend_from_slice(&rows[at..at + 2]);
                    }
                }
            }
            mask_bytes = if want_mask { plane_bytes } else { 0 };
            if want_mask {
                attach(&mut data, reshape(&to_planes(&solid, width, height, 1, true, Fetch::Words), word_row, word_row), options.mask_before);
            }
        }
        Layout::Chunky => {
            let bits = match options.bits {
                8 | 4 | 2 | 1 => usize::from(options.bits),
                _ => return Err(crate::i18n::tr("Chunky pixels can be 8, 4, 2 or 1 bits.").into()),
            };
            row = round_up((width * bits).div_ceil(8), pad);
            data = vec![0u8; row * height];
            for y in 0..height {
                for x in 0..width {
                    let v = values[y * width + x] & (0xFFu16 >> (8 - bits)) as u8;
                    let bit = x * bits;
                    data[y * row + bit / 8] |= v << (8 - bits - bit % 8);
                }
            }
            plane_bytes = data.len();
            planes_shown = bits;
            mask_bytes = if want_mask { plane_bytes_of_mask(plane_row, height) } else { 0 };
            if want_mask {
                attach(&mut data, mask_rows(), options.mask_before);
            }
        }
    }

    let palette = palette_bytes(page, options.palette, 1usize << planes_shown.min(8));
    let mut exported = Exported { width, height, planes: planes_shown, data, palette, row_bytes: row, plane_bytes, mask_bytes, source: None };
    if options.output == Output::Source {
        exported.source = Some(source(&exported, options));
    }
    Ok(exported)
}

/// The mask put after the data, or before it.
fn attach(data: &mut Vec<u8>, mask: Vec<u8>, before: bool) {
    if before {
        data.splice(0..0, mask);
    } else {
        data.extend(mask);
    }
}

fn plane_bytes_of_mask(plane_row: usize, height: usize) -> usize {
    plane_row * height
}

/// The palette's colours as bytes, as many as the planes can choose from.
fn palette_bytes(page: &Page, form: PaletteForm, wanted: usize) -> Vec<u8> {
    let own = if page.palette.half_bright { page.palette.colours.len() / 2 } else { page.palette.colours.len() };
    let colours = &page.palette.colours[..own.min(wanted)];
    let mut out = Vec::new();
    match form {
        PaletteForm::None => {}
        PaletteForm::Amiga12 => colours.iter().for_each(|&c| out.extend(word12(c).to_be_bytes())),
        PaletteForm::Aga24 => {
            for &c in colours {
                out.extend(word12(c).to_be_bytes());
                out.extend(word12(c.map(|v| v << 4)).to_be_bytes());
            }
        }
        PaletteForm::Rgb => colours.iter().for_each(|c| out.extend(c)),
    }
    out
}

/// `dc.b` or `dc.w` lines, 16 values to a line.
fn dc_lines(out: &mut String, bytes: &[u8], words: bool) {
    use std::fmt::Write;
    let size = if words { 2 } else { 1 };
    for line in bytes.chunks(16 * size) {
        let values: Vec<String> = line.chunks(size).map(|v| if words { format!("${:02x}{:02x}", v[0], v[1]) } else { format!("${:02x}", v[0]) }).collect();
        let _ = writeln!(out, "        dc.{}    {}", if words { 'w' } else { 'b' }, values.join(","));
    }
}

/// The data and palette as assembler source, in the syntax of Limoniter's assembler.
fn source(e: &Exported, options: &Options) -> String {
    use std::fmt::Write;
    let label = crate::quantise::identifier(&options.label);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "; {}",
        crate::i18n::tf!("{} x {} pixels, {} planes, {}, rows of {} bytes", e.width, e.height, e.planes, crate::i18n::tr(options.layout.name()), e.row_bytes)
    );
    if options.layout == Layout::Chunky {
        let _ = writeln!(out, "; {}", crate::i18n::tf!("{} bits a pixel", e.planes));
    }
    if e.mask_bytes > 0 {
        let _ = writeln!(out, "; {}", crate::i18n::tf!("with a mask plane of {} bytes", e.mask_bytes));
    }
    let _ = writeln!(out, "{label}:");
    dc_lines(&mut out, &e.data, e.data.len().is_multiple_of(2));
    if !e.palette.is_empty() {
        let _ = writeln!(out, "; {}", crate::i18n::tf!("The palette: {} bytes", e.palette.len()));
        let _ = writeln!(out, "{label}_palette:");
        dc_lines(&mut out, &e.palette, options.palette != PaletteForm::Rgb && e.palette.len().is_multiple_of(2));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amiga_planar::from_planes;
    use crate::paint::format::Format;
    use crate::paint::page::Ink;

    /// A page 10 wide and 2 tall of 4 colours; row 0 is 0,1,2,3,0,1,2,3,0,1 and row 1 is 3,3,3,3,3,3,3,3,2,2.
    fn small() -> Page {
        let mut page = Page::new(Format::custom(10, 2, 4));
        page.begin_stroke("fill");
        for x in 0..10 {
            page.plot(x, 0, Ink::Index((x % 4) as u8));
            page.plot(x, 1, Ink::Index(if x < 8 { 3 } else { 2 }));
        }
        page.end_stroke();
        page
    }

    fn with(layout: Layout) -> Options {
        Options { layout, ..Options::default() }
    }

    #[test]
    fn interleaved_planes_are_a_row_of_each_plane_in_turn() {
        let e = export(&small(), &with(Layout::Interleaved)).unwrap();
        // Row 0, plane 0 (bit 0 of 0,1,2,3,0,1,2,3,0,1): 0101 0101 01 -> $55 $40; plane 1: 0011 0011 00 -> $33 $00.
        // Row 1, plane 0: 1111 1111 00 -> $FF $00; plane 1: 1111 1111 11 -> $FF $C0.
        assert_eq!(e.data, [0x55, 0x40, 0x33, 0x00, 0xFF, 0x00, 0xFF, 0xC0]);
        assert_eq!((e.row_bytes, e.plane_bytes, e.planes, e.mask_bytes), (2, 4, 2, 0));
    }

    #[test]
    fn consecutive_planes_are_each_plane_whole() {
        let e = export(&small(), &with(Layout::Consecutive)).unwrap();
        assert_eq!(e.data, [0x55, 0x40, 0xFF, 0x00, 0x33, 0x00, 0xFF, 0xC0]);
    }

    #[test]
    fn the_atari_st_has_a_word_of_each_plane_for_each_16_pixels() {
        let e = export(&small(), &with(Layout::AtariSt)).unwrap();
        assert_eq!(e.data, [0x55, 0x40, 0x33, 0x00, 0xFF, 0x00, 0xFF, 0xC0]);
        // A wider one has two groups a row: plane 0 and 1 of the first 16, then of the next.
        let mut wide = Page::new(Format::custom(20, 1, 4));
        wide.begin_stroke("x");
        wide.plot(0, 0, Ink::Index(1));
        wide.plot(16, 0, Ink::Index(2));
        wide.end_stroke();
        let e = export(&wide, &with(Layout::AtariSt)).unwrap();
        assert_eq!(e.data, [0x80, 0, 0, 0, 0, 0, 0x80, 0]);
        assert_eq!(e.row_bytes, 8);
    }

    #[test]
    fn chunky_pixels_pack_the_first_pixel_high() {
        let page = small();
        let mut o = with(Layout::Chunky);
        let e = export(&page, &o).unwrap();
        assert_eq!(e.data, [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2]);
        assert_eq!((e.row_bytes, e.planes), (10, 8));
        o.bits = 4;
        assert_eq!(export(&page, &o).unwrap().data, [0x01, 0x23, 0x01, 0x23, 0x01, 0x00, 0x33, 0x33, 0x33, 0x33, 0x22, 0x00]);
        o.bits = 2;
        o.padding = Padding::Byte;
        // Row 0: 00 01 10 11 | 00 01 10 11 | 00 01; row 1: 11 11 11 11 | 11 11 11 11 | 10 10.
        assert_eq!(export(&page, &o).unwrap().data, [0x1B, 0x1B, 0x10, 0xFF, 0xFF, 0xA0]);
        o.bits = 1;
        let e = export(&page, &o).unwrap();
        assert_eq!(e.data, [0x55, 0x40, 0xFF, 0x00], "bit 0 only, rows of two bytes");
        o.bits = 3;
        assert!(export(&page, &o).is_err());
    }

    #[test]
    fn what_is_written_reads_back() {
        let page = small();
        let flat = page.flatten().index;
        for layout in [Layout::Interleaved, Layout::Consecutive] {
            for (padding, fetch) in [(Padding::Word, Fetch::Words), (Padding::Long, Fetch::Longs), (Padding::Quad, Fetch::Quads)] {
                let e = export(&page, &Options { layout, padding, ..Options::default() }).unwrap();
                assert_eq!(e.row_bytes, row_bytes(10, fetch));
                assert_eq!(from_planes(&e.data, 10, 2, e.planes, layout == Layout::Interleaved, fetch), flat, "{layout:?} {padding:?}");
            }
        }
    }

    #[test]
    fn rows_are_padded_as_asked_and_planes_are_chosen() {
        let page = small();
        let byte = export(&page, &Options { padding: Padding::Byte, ..Options::default() }).unwrap();
        assert_eq!(byte.row_bytes, 2, "10 pixels need two bytes");
        let mut narrow = Page::new(Format::custom(8, 1, 2));
        narrow.begin_stroke("x");
        narrow.plot(0, 0, Ink::Index(1));
        narrow.end_stroke();
        assert_eq!(export(&narrow, &Options { padding: Padding::Byte, ..Options::default() }).unwrap().data, [0x80]);
        assert_eq!(export(&narrow, &Options::default()).unwrap().data, [0x80, 0x00]);
        assert_eq!(export(&narrow, &Options { padding: Padding::Quad, ..Options::default() }).unwrap().data.len(), 8);
        let three = export(&page, &Options { planes: Some(3), ..Options::default() }).unwrap();
        assert_eq!((three.planes, three.data.len()), (3, 12));
        assert_eq!(default_planes(&page), 2);
    }

    /// 10 by 2 with the index 3 as the see-through colour: the mask is on where the colour isn't 3.
    #[test]
    fn a_mask_plane_goes_after_or_among_the_planes() {
        let page = small();
        let mut o = Options { mask: Some(MaskFrom::Transparent(3)), ..Options::default() };
        // Row 0 solid where not 3: 1110 1110 11; row 1: 0000 0000 11.
        let after = export(&page, &o).unwrap();
        assert_eq!(after.data, [0x55, 0x40, 0x33, 0x00, 0xFF, 0x00, 0xFF, 0xC0, 0xEE, 0xC0, 0x00, 0xC0]);
        assert_eq!(after.mask_bytes, 4);
        o.mask_at = MaskAt::Interleaved;
        let among = export(&page, &o).unwrap();
        assert_eq!(among.data, [0x55, 0x40, 0x33, 0x00, 0xEE, 0xC0, 0xFF, 0x00, 0xFF, 0xC0, 0x00, 0xC0]);
        // The layers' own mask: a second layer with one pixel solid, over a clear background.
        let mut layered = Page::new(Format::custom(8, 1, 2));
        layered.layers[0].mask.fill(0);
        layered.begin_stroke("x");
        layered.plot(1, 0, Ink::Index(1));
        layered.end_stroke();
        let e = export(&layered, &Options { mask: Some(MaskFrom::Layers), padding: Padding::Byte, ..Options::default() }).unwrap();
        assert_eq!(e.data, [0x40, 0x40], "plane 0 then a mask with only pixel 1 solid");
    }

    #[test]
    fn a_rectangle_can_be_taken() {
        let e = export(&small(), &Options { rect: Some(Rect::new(8, 0, 10, 2)), layout: Layout::Chunky, ..Options::default() }).unwrap();
        assert_eq!((e.width, e.height), (2, 2));
        assert_eq!(e.data, [0, 1, 2, 2]);
        assert!(export(&small(), &Options { rect: Some(Rect::new(50, 50, 60, 60)), ..Options::default() }).is_err());
    }

    #[test]
    fn the_palette_comes_in_each_form() {
        let mut page = small();
        page.palette.colours[1] = [0x12, 0x34, 0x56];
        page.palette.depth = 8;
        let words = |p: PaletteForm| export(&page, &Options { palette: p, ..Options::default() }).unwrap().palette;
        assert_eq!(words(PaletteForm::None), Vec::<u8>::new());
        assert_eq!(&words(PaletteForm::Amiga12)[2..4], [0x01, 0x35], "the high nibbles: $0135");
        assert_eq!(words(PaletteForm::Amiga12).len(), 8);
        assert_eq!(&words(PaletteForm::Aga24)[4..8], [0x01, 0x35, 0x02, 0x46], "high nibbles $0135, then low nibbles $0246");
        assert_eq!(&words(PaletteForm::Rgb)[3..6], [0x12, 0x34, 0x56]);
    }

    #[test]
    fn the_source_assembles_to_the_binary() {
        use crate::asm::{assemble, m68k::M68k};
        let page = small();
        for layout in Layout::ALL {
            for palette in [PaletteForm::Amiga12, PaletteForm::Aga24, PaletteForm::Rgb] {
                let o = Options { layout, palette, mask: Some(MaskFrom::Transparent(3)), output: Output::Source, label: "my pic".into(), ..Options::default() };
                let e = export(&page, &o).unwrap();
                let text = e.source.clone().unwrap();
                assert!(text.contains("my_pic:"), "{text}");
                let assembly = assemble(&M68k, std::path::Path::new("t.s"), &format!("        org $1000\n{text}"), &|_| Err("no".into()));
                assert!(assembly.ok(), "{:?}\n{text}", assembly.problems);
                let end = 0x1000 + (e.data.len() + e.palette.len()) as i64;
                let mut expected = e.data.clone();
                expected.extend(&e.palette);
                assert_eq!(assembly.image(0x1000, end), expected, "{layout:?} {palette:?}");
                assert_eq!(e.file(), text.as_bytes());
            }
        }
        // 16 values to a line.
        let wide = Page::new(Format::custom(160, 4, 2));
        let text = export(&wide, &Options { output: Output::Source, ..Options::default() }).unwrap().source.unwrap();
        assert!(text.lines().filter(|l| l.contains("dc.")).all(|l| l.matches('$').count() <= 16));
        assert!(text.contains("dc.w"));
    }

    #[test]
    fn a_picture_of_colours_cant_be_exported_as_planes() {
        let mut format = Format::custom(4, 4, 16);
        format.kind = crate::paint::format::Kind::Ham6;
        assert!(export(&Page::new(format), &Options::default()).is_err());
    }
}

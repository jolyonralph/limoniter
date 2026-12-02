//! BASIC's `BSAVE` screen dumps of the PC's graphics cards: a 7-byte header (0xFD, the segment, the offset and the
//! length, each a little-endian word) and then the video memory as it was.
//!
//! - CGA 320x200 in 4 colours and 640x200 in 2: 16384 bytes at B800:0000. Two bits (or one) a pixel, the leftmost in
//!   the top bits; the even lines are in the first 8000 bytes and the odd lines from offset 0x2000 on, 80 bytes a line.
//! - Hercules 720x348: 32768 bytes at B000:0000, one bit a pixel, 90 bytes a line, four banks of 0x2000 bytes: line
//!   `y` is line `y / 4` of bank `y % 4`.
//! - VGA mode 13h 320x200 in 256 colours: 64000 bytes at A000:0000, a byte a pixel. (The palette isn't in the file.)

use super::flatten;
use super::page::{Page, Surface};
use crate::i18n::tr;

/// How a card keeps its screen.
#[derive(Clone, Copy)]
struct Layout {
    segment: u16,
    len: usize,
    width: usize,
    height: usize,
    bits: usize,
    /// Bytes in a line, the lines in a bank and the bank's size: CGA's two banks and Hercules' four.
    line: usize,
    banks: usize,
    bank: usize,
}

fn layout(id: &str) -> Option<Layout> {
    let cga = |width, bits| Layout { segment: 0xB800, len: 16384, width, height: 200, bits, line: 80, banks: 2, bank: 0x2000 };
    Some(match id {
        "pc-cga-0-low" | "pc-cga-0-high" | "pc-cga-1-low" | "pc-cga-1-high" | "pc-cga-5-low" | "pc-cga-5-high" => cga(320, 2),
        "pc-cga-640" => cga(640, 1),
        "pc-hercules-green" | "pc-hercules-amber" | "pc-hercules-white" => Layout { segment: 0xB000, len: 32768, width: 720, height: 348, bits: 1, line: 90, banks: 4, bank: 0x2000 },
        "pc-vga-13h" => Layout { segment: 0xA000, len: 64000, width: 320, height: 200, bits: 8, line: 320, banks: 1, bank: 64000 },
        _ => return None,
    })
}

/// Whether a picture of this machine can be saved as a BSAVE file.
pub fn supports(id: &str) -> bool {
    layout(id).is_some()
}

/// Where in memory line `y` starts.
fn line_at(l: &Layout, y: usize) -> usize {
    (y % l.banks) * l.bank + (y / l.banks) * l.line
}

/// The picture as a BSAVE file of its card's memory.
pub fn bsave_bytes(page: &Page) -> Result<Vec<u8>, String> {
    let l = layout(page.format.id).ok_or_else(|| tr("A BSAVE screen dump can be made of the PC's CGA, Hercules and VGA mode 13h pictures.").to_string())?;
    let index = flatten::flatten(page).index;
    let mut mem = vec![0u8; l.len];
    for y in 0..l.height {
        let at = line_at(&l, y);
        for x in 0..l.width {
            let v = index[y * l.width + x] & ((1u16 << l.bits) - 1) as u8;
            let bit = x * l.bits;
            mem[at + bit / 8] |= v << (8 - l.bits - bit % 8);
        }
    }
    let mut out = vec![0xFD];
    out.extend_from_slice(&l.segment.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(l.len as u16).to_le_bytes());
    out.extend_from_slice(&mem);
    Ok(out)
}

/// Whether the bytes are a BSAVE dump of a screen this module knows.
pub fn looks_like(bytes: &[u8]) -> bool {
    layout_of(bytes).is_some()
}

/// The layout (and the preset it is a picture of) by the header's segment and length and the size of the file.
fn layout_of(bytes: &[u8]) -> Option<(Layout, &'static str)> {
    if bytes.len() < 8 || bytes[0] != 0xFD {
        return None;
    }
    let (segment, len) = (u16::from_le_bytes([bytes[1], bytes[2]]), usize::from(u16::from_le_bytes([bytes[5], bytes[6]])));
    let (id, l) = [("pc-cga-1-high", 0xB800, 16384), ("pc-hercules-white", 0xB000, 32768), ("pc-vga-13h", 0xA000, 64000)].into_iter().find(|&(_, s, n)| s == segment && n == len).map(|(id, ..)| (id, layout(id)))?;
    let l = l?;
    (bytes.len() >= 7 + l.len).then_some((l, id))
}

/// A BSAVE dump as a picture of the card: CGA's 4 colours with palette 1 (a 2-bit dump whose segment is B800), or
/// Hercules, or VGA 13h with its standard palette.
pub fn decode(bytes: &[u8]) -> Result<Page, String> {
    let (l, id) = layout_of(bytes).ok_or_else(|| tr("This isn't a BSAVE dump of a PC screen that Paint knows.").to_string())?;
    let mem = &bytes[7..7 + l.len];
    let mut page = super::editor::new_page(super::format::preset(id).ok_or_else(|| id.to_string())?);
    let mut index = vec![0u8; l.width * l.height];
    for y in 0..l.height {
        let at = line_at(&l, y);
        for x in 0..l.width {
            let bit = x * l.bits;
            index[y * l.width + x] = (mem[at + bit / 8] >> (8 - l.bits - bit % 8)) & ((1u16 << l.bits) - 1) as u8;
        }
    }
    page.layers[0].surface = Surface::Indexed(index);
    page.layers[0].mask.fill(255);
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;
    use crate::paint::format;

    fn patterned(id: &str) -> Page {
        let mut page = new_page(format::preset(id).unwrap());
        let n = page.palette.len();
        let (w, h) = (page.width, page.height);
        page.layers[0].surface = Surface::Indexed((0..w * h).map(|i| ((i * 7 + i / w) % n) as u8).collect());
        page
    }

    #[test]
    fn cga_four_colours_is_16384_bytes_with_interleaved_lines() {
        let mut page = new_page(format::preset("pc-cga-1-high").unwrap());
        if let Surface::Indexed(v) = &mut page.layers[0].surface {
            v[0] = 3;
            v[1] = 1;
            v[320] = 2; // the first pixel of line 1
        }
        let b = bsave_bytes(&page).unwrap();
        assert_eq!(&b[..7], &[0xFD, 0x00, 0xB8, 0x00, 0x00, 0x00, 0x40]);
        assert_eq!(b.len(), 7 + 16384);
        assert_eq!(b[7], 0b1101_0000, "pixels 3 and 1 in the top bits");
        assert_eq!(b[7 + 0x2000], 0b1000_0000, "line 1 is in the odd bank");
    }

    #[test]
    fn cga_and_vga_dumps_read_back_as_they_were_written() {
        for id in ["pc-cga-1-high", "pc-vga-13h", "pc-hercules-white"] {
            let page = patterned(id);
            let b = bsave_bytes(&page).unwrap();
            assert!(looks_like(&b), "{id}");
            let back = decode(&b).unwrap();
            let fixed = if id.starts_with("pc-cga") { "pc-cga-1-high" } else { id };
            assert_eq!(back.format.id, fixed);
            assert_eq!(flatten::flatten(&back).index, flatten::flatten(&page).index, "{id}");
        }
    }

    #[test]
    fn cga_hi_res_and_hercules_have_their_sizes_and_the_others_are_refused() {
        assert_eq!(bsave_bytes(&patterned("pc-cga-640")).unwrap().len(), 7 + 16384);
        let h = bsave_bytes(&patterned("pc-hercules-green")).unwrap();
        assert_eq!((h.len(), h[2]), (7 + 32768, 0xB0));
        assert_eq!(bsave_bytes(&patterned("pc-vga-13h")).unwrap().len(), 7 + 64000);
        assert!(bsave_bytes(&patterned("pc-ega-640")).is_err());
        assert!(!looks_like(&[0xFD, 0, 0xB8, 0, 0, 0, 0x40, 1, 2]));
    }
}

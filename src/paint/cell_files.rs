//! Pictures of the cell machines as their own files: a Spectrum screen (.scr, and a .tap that shows it), a Timex
//! hi-colour screen (.scr of 12288 bytes), a C64 Koala (.koa), Art Studio (.art, hires) or Advanced Art Studio
//! (.ocp, multicolour) picture, and an MSX screen 2 (.sc2, as BSAVEd). A picture is turned into the machine's
//! bytes cell by cell: the colours each cell uses become its INK and PAPER (with BRIGHT), the C64's screen and colour
//! RAM, or the MSX's colour byte, and the pixels become the bitmap. The opposite turns a file into a one-layer
//! picture of its machine. All plain data, so it is tested without a window.
//!
//! A picture that has been through Paint's cell rules never has more colours in a cell than the machine allows; if
//! one does (a page made some other way), the cell keeps its most used colours and the others become the nearest.
//! A cell with a single colour takes it for the paper (or the background) and a contrasting one for its ink, so that
//! painting in the cell later starts from something visible.

use super::flatten;
use super::format::{self, Format};
use super::page::{Page, Surface};
use crate::i18n::tr;
use crate::screen_designer::row_offset;

/// The kinds of file written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellFile {
    /// A Spectrum or Timex hi-colour screen: 6912 or 12288 bytes.
    Scr,
    /// A Spectrum tape that shows the screen.
    Tap,
    /// Koala Painter, multicolour.
    Koala,
    /// OCP Art Studio, hires.
    ArtStudio,
    /// OCP Advanced Art Studio, multicolour.
    AdvancedArtStudio,
    /// MSX screen 2's video memory, BSAVEd.
    Sc2,
}

impl CellFile {
    /// The ending a new file of this kind gets.
    pub fn extension(self) -> &'static str {
        match self {
            CellFile::Scr => "scr",
            CellFile::Tap => "tap",
            CellFile::Koala => "koa",
            CellFile::ArtStudio => "art",
            CellFile::AdvancedArtStudio => "ocp",
            CellFile::Sc2 => "sc2",
        }
    }

    /// The kinds a picture of this machine can be saved as, the usual one first (empty for the other machines).
    pub fn for_format(id: &str) -> &'static [CellFile] {
        match id {
            "zx-spectrum" => &[CellFile::Scr, CellFile::Tap],
            "zx-timex-hicolour" => &[CellFile::Scr],
            "c64-multicolour" => &[CellFile::Koala, CellFile::AdvancedArtStudio],
            "c64-hires" => &[CellFile::ArtStudio],
            "msx-screen2" => &[CellFile::Sc2],
            _ => &[],
        }
    }

    /// The kind a name's ending asks for, for a picture of this machine.
    pub fn of_name(name: &str, format_id: &str) -> Option<CellFile> {
        let ext = name.rsplit_once('.')?.1.to_lowercase();
        let kind = match ext.as_str() {
            "scr" => CellFile::Scr,
            "tap" => CellFile::Tap,
            "koa" | "kla" => CellFile::Koala,
            "art" | "aas" => CellFile::ArtStudio,
            "ocp" => CellFile::AdvancedArtStudio,
            "sc2" => CellFile::Sc2,
            _ => return None,
        };
        CellFile::for_format(format_id).contains(&kind).then_some(kind)
    }
}

/// Whether a name's ending is one of these files' (so the file is worth looking into).
pub fn is_cell_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| matches!(e.to_lowercase().as_str(), "scr" | "koa" | "kla" | "art" | "aas" | "ocp" | "sc2"))
}

// ---------- Choosing colours ----------

fn dist(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).pow(2)).sum()
}

/// The colours a cell uses, most used first (ties by number), at most `n`.
fn most_used(cell: &[u8], n: usize, skip: Option<u8>) -> Vec<u8> {
    let mut counts = [0usize; 256];
    for &c in cell {
        counts[usize::from(c)] += 1;
    }
    let mut used: Vec<u8> = (0..=255u8).filter(|&c| counts[usize::from(c)] > 0 && Some(c) != skip).collect();
    used.sort_by(|&a, &b| counts[usize::from(b)].cmp(&counts[usize::from(a)]).then(a.cmp(&b)));
    used.truncate(n);
    used
}

/// The colour of `among` nearest to `c`, as the palette shows them.
fn nearest(c: u8, among: &[u8], colours: &[[u8; 3]]) -> u8 {
    let at = |i: u8| colours.get(usize::from(i)).copied().unwrap_or([0; 3]);
    among.iter().copied().min_by_key(|&a| dist(at(a), at(c))).unwrap_or(c)
}

/// A cell's INK and PAPER (or foreground and background), put in colour number order when asked: the lower the
/// PAPER, so that the same two colours are the same way round in every cell.
fn in_order(ink: u8, paper: u8, normal: bool) -> (u8, u8) {
    if normal && paper > ink { (paper, ink) } else { (ink, paper) }
}

/// The colour to put with a cell's only one, so that it can be told apart.
fn contrast(c: u8, dark: u8, light: u8) -> u8 {
    if c == light { dark } else { light }
}

// ---------- The Spectrum and Timex ----------

/// One cell's INK, PAPER and BRIGHT: the colours (0 to 7 plus 8 for bright) of its pixels.
fn spectrum_cell(cell: &[u8]) -> (u8, u8, bool) {
    // BRIGHT is the cell's if any colour in it is a bright one that isn't black; black alone keeps what it was.
    let bright = cell.iter().any(|&c| c >= 9) || (!cell.iter().any(|&c| (1..8).contains(&c)) && cell.contains(&8));
    let keys: Vec<u8> = cell.iter().map(|&c| c & 7).collect();
    let kept = most_used(&keys, 2, None);
    let paper = kept[0];
    let ink = kept.get(1).copied().unwrap_or(if paper < 4 { 7 } else { 0 });
    (ink, paper, bright)
}

/// The screen's bytes: 6912 for the Spectrum (a bitmap and an attribute for each 8x8), 12288 for the Timex (an
/// attribute for each 8x1, laid out as the bitmap is).
fn spectrum_bytes(index: &[u8], flash: &[bool], cell_h: usize, normal: bool) -> Vec<u8> {
    let timex = cell_h == 1;
    let mut out = vec![0u8; if timex { 12288 } else { 6912 }];
    for cy in 0..192 / cell_h {
        for cx in 0..32 {
            let mut cell = Vec::with_capacity(8 * cell_h);
            for row in 0..cell_h {
                let y = cy * cell_h + row;
                cell.extend_from_slice(&index[y * 256 + cx * 8..y * 256 + cx * 8 + 8]);
            }
            let (ink, paper, bright) = spectrum_cell(&cell);
            let (ink, paper) = in_order(ink, paper, normal);
            let kept: Vec<u8> = if ink == paper { vec![paper] } else { vec![ink, paper] };
            for row in 0..cell_h {
                let y = cy * cell_h + row;
                let mut byte = 0u8;
                for x in 0..8 {
                    let key = index[y * 256 + cx * 8 + x] & 7;
                    let key = if kept.contains(&key) { key } else { nearest(key, &kept, &crate::retro_convert::SPECTRUM) };
                    if key == ink && ink != paper {
                        byte |= 0x80 >> x;
                    }
                }
                out[row_offset(y) + cx] = byte;
            }
            let flashing = flash.get(cy * 32 + cx).copied().unwrap_or(false);
            let attribute = u8::from(flashing) << 7 | u8::from(bright) << 6 | paper << 3 | ink;
            if timex {
                for row in 0..cell_h {
                    out[6144 + row_offset(cy * cell_h + row) + cx] = attribute;
                }
            } else {
                out[6144 + cy * 32 + cx] = attribute;
            }
        }
    }
    out
}

/// A Spectrum or Timex screen as the picture's colours and each cell's FLASH.
fn spectrum_read(data: &[u8], cell_h: usize) -> (Vec<u8>, Vec<bool>) {
    let mut index = vec![0u8; 256 * 192];
    let mut flash = vec![false; 32 * (192 / cell_h)];
    for y in 0..192 {
        for cx in 0..32 {
            let attribute = match data.get(6144..) {
                Some(a) if cell_h == 1 && a.len() >= 6144 => a[row_offset(y) + cx],
                Some(a) if cell_h == 8 && a.len() >= 768 => a[(y / 8) * 32 + cx],
                _ => 0x38,
            };
            let step = if attribute & 0x40 != 0 { 8 } else { 0 };
            let (ink, paper) = ((attribute & 7) + step, ((attribute >> 3) & 7) + step);
            if y % cell_h == 0 {
                flash[(y / cell_h) * 32 + cx] = attribute & 0x80 != 0;
            }
            let byte = data[row_offset(y) + cx];
            for x in 0..8 {
                index[y * 256 + cx * 8 + x] = if byte & (0x80 >> x) != 0 { ink } else { paper };
            }
        }
    }
    (index, flash)
}

// ---------- The C64 ----------

const C64_COLOURS: [[u8; 3]; 16] = crate::c64_gfx::PEPTO;

/// Hires: a bitmap, and a screen RAM byte of INK (set bits) and PAPER for each 8x8 cell.
fn c64_hires_cells(index: &[u8], normal: bool) -> (Vec<u8>, Vec<u8>) {
    let mut bitmap = vec![0u8; 8000];
    let mut screen = vec![0u8; 1000];
    for cy in 0..25 {
        for cx in 0..40 {
            let mut cell = Vec::with_capacity(64);
            for row in 0..8 {
                let y = cy * 8 + row;
                cell.extend_from_slice(&index[y * 320 + cx * 8..y * 320 + cx * 8 + 8]);
            }
            let kept = most_used(&cell, 2, None);
            let paper = kept[0];
            let ink = kept.get(1).copied().unwrap_or_else(|| contrast(paper, 0, 1));
            let (ink, paper) = in_order(ink, paper, normal);
            screen[cy * 40 + cx] = ink << 4 | paper;
            for row in 0..8 {
                let y = cy * 8 + row;
                let mut byte = 0u8;
                for x in 0..8 {
                    let c = index[y * 320 + cx * 8 + x];
                    let c = if c == ink || c == paper { c } else { nearest(c, &kept, &C64_COLOURS) };
                    if c == ink && ink != paper {
                        byte |= 0x80 >> x;
                    }
                }
                bitmap[(cy * 40 + cx) * 8 + row] = byte;
            }
        }
    }
    (bitmap, screen)
}

/// Multicolour: a bitmap of pixel pairs, screen RAM (the two nibbles are bit pairs 01 and 10) and colour RAM (11).
fn c64_multi_cells(index: &[u8], background: u8) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut bitmap = vec![0u8; 8000];
    let mut screen = vec![0u8; 1000];
    let mut colour = vec![0u8; 1000];
    for cy in 0..25 {
        for cx in 0..40 {
            let mut cell = Vec::with_capacity(32);
            for row in 0..8 {
                let y = cy * 8 + row;
                cell.extend_from_slice(&index[y * 160 + cx * 4..y * 160 + cx * 4 + 4]);
            }
            let mut kept = most_used(&cell, 3, Some(background));
            kept.sort();
            let mut slots = kept.clone();
            slots.resize(3, background);
            screen[cy * 40 + cx] = slots[0] << 4 | slots[1];
            colour[cy * 40 + cx] = slots[2];
            let mut allowed = kept.clone();
            allowed.push(background);
            for row in 0..8 {
                let y = cy * 8 + row;
                let mut byte = 0u8;
                for x in 0..4 {
                    let c = index[y * 160 + cx * 4 + x];
                    let c = if allowed.contains(&c) { c } else { nearest(c, &allowed, &C64_COLOURS) };
                    let bits = if c == background { 0 } else { 1 + kept.iter().position(|&k| k == c).unwrap_or(0) as u8 };
                    byte |= bits << (6 - 2 * x);
                }
                bitmap[(cy * 40 + cx) * 8 + row] = byte;
            }
        }
    }
    (bitmap, screen, colour)
}

fn c64_bitmap(mode: crate::c64_gfx::Mode, bitmap: Vec<u8>, screen: Vec<u8>, colour: Vec<u8>, background: u8) -> crate::c64_gfx::Bitmap {
    crate::c64_gfx::Bitmap { mode, bitmap, screens: vec![screen], colour, background, border: 0, error: 0.0 }
}

/// The colours of a Koala, Art Studio or Advanced Art Studio file, and where each part is.
struct C64Layout {
    multicolour: bool,
    screen: usize,
    colour: Option<usize>,
    background: Option<usize>,
}

fn c64_kind(bytes: &[u8]) -> Option<C64Layout> {
    let load = u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]);
    match (load, bytes.len()) {
        (0x6000, 10003..=10006) => Some(C64Layout { multicolour: true, screen: 8002, colour: Some(9002), background: Some(10002) }),
        (0x2000, 9009) => Some(C64Layout { multicolour: false, screen: 8002, colour: None, background: None }),
        (0x2000, 10018) => Some(C64Layout { multicolour: true, screen: 8002, colour: Some(9018), background: Some(9003) }),
        _ => None,
    }
}

/// The colours of a C64 file as a picture (320x200, or 160x200 in multicolour), and its background.
fn c64_read(bytes: &[u8], l: &C64Layout) -> (Vec<u8>, u8) {
    let background = l.background.map_or(0, |at| bytes[at] & 15);
    let width = if l.multicolour { 160 } else { 320 };
    let mut index = vec![0u8; width * 200];
    for cy in 0..25 {
        for cx in 0..40 {
            let cell = cy * 40 + cx;
            let s = bytes[l.screen + cell];
            let k = l.colour.map_or(0, |at| bytes[at + cell]) & 15;
            for row in 0..8 {
                let byte = bytes[2 + cell * 8 + row];
                let y = cy * 8 + row;
                if l.multicolour {
                    for x in 0..4 {
                        index[y * 160 + cx * 4 + x] = match (byte >> (6 - 2 * x)) & 3 {
                            0 => background,
                            1 => s >> 4,
                            2 => s & 15,
                            _ => k,
                        };
                    }
                } else {
                    for x in 0..8 {
                        index[y * 320 + cx * 8 + x] = if byte & (0x80 >> x) != 0 { s >> 4 } else { s & 15 };
                    }
                }
            }
        }
    }
    (index, background)
}

// ---------- The MSX ----------

const MSX_HEADER: [u8; 7] = [0xFE, 0x00, 0x00, 0xFF, 0x37, 0x00, 0x00];
const MSX_VRAM: usize = 0x3800;

/// Screen 2's video memory from 0 to &37FF, BSAVEd: the patterns, a name table in order, a sprite list that ends at
/// once, and the colours (a foreground and a background nibble for each 8x1).
fn msx_bytes(index: &[u8], normal: bool) -> Vec<u8> {
    let mut vram = vec![0u8; MSX_VRAM];
    for i in 0..768 {
        vram[0x1800 + i] = (i & 255) as u8;
    }
    vram[0x1B00] = 0xD0;
    for cy in 0..24 {
        for cx in 0..32 {
            for row in 0..8 {
                let y = cy * 8 + row;
                let at = (cy * 32 + cx) * 8 + row;
                let cell = &index[y * 256 + cx * 8..y * 256 + cx * 8 + 8];
                let kept = most_used(cell, 2, None);
                let back = kept[0];
                let fore = kept.get(1).copied().unwrap_or_else(|| contrast(back, 1, 15));
                let (fore, back) = in_order(fore, back, normal);
                let mut byte = 0u8;
                for (x, &c) in cell.iter().enumerate() {
                    let c = if c == fore || c == back { c } else { nearest(c, &kept, &crate::retro_convert::TMS9918) };
                    if c == fore && fore != back {
                        byte |= 0x80 >> x;
                    }
                }
                vram[at] = byte;
                vram[0x2000 + at] = fore << 4 | back;
            }
        }
    }
    let mut out = MSX_HEADER.to_vec();
    out.extend(vram);
    out
}

fn msx_read(bytes: &[u8]) -> Vec<u8> {
    let vram = &bytes[7..];
    let mut index = vec![0u8; 256 * 192];
    for cy in 0..24 {
        for cx in 0..32 {
            for row in 0..8 {
                let y = cy * 8 + row;
                let at = (cy * 32 + cx) * 8 + row;
                let (pattern, colours) = (vram[at], vram[0x2000 + at]);
                for x in 0..8 {
                    index[y * 256 + cx * 8 + x] = if pattern & (0x80 >> x) != 0 { colours >> 4 } else { colours & 15 };
                }
            }
        }
    }
    index
}

// ---------- Saving and opening ----------

/// A picture as the bytes of a machine's file. `name` is what the tape calls the screen.
pub fn encode(page: &Page, kind: CellFile, name: &str) -> Result<Vec<u8>, String> {
    use crate::c64_gfx::Mode;
    let id = page.format.id;
    if !CellFile::for_format(id).contains(&kind) {
        return Err(tr("This kind of file is for a picture of the machine it is made for.").to_string());
    }
    let flat = flatten::flatten(page);
    let index = &flat.index;
    let normal = page.format.cells.is_some_and(|c| c.normal_order);
    let bytes = match kind {
        CellFile::Scr | CellFile::Tap => {
            let cell_h = page.format.cells.map_or(8, |c| c.height);
            let scr = spectrum_bytes(index, &page.flash, cell_h, normal);
            Some(if kind == CellFile::Tap { crate::retro_convert::spectrum_tape(name, &scr) } else { scr })
        }
        CellFile::ArtStudio => {
            let (bitmap, screen) = c64_hires_cells(index, normal);
            c64_bitmap(Mode::Hires, bitmap, screen, vec![0; 1000], 0).art_studio()
        }
        CellFile::Koala | CellFile::AdvancedArtStudio => {
            let (bitmap, screen, colour) = c64_multi_cells(index, page.background & 15);
            let b = c64_bitmap(Mode::Multicolour, bitmap, screen, colour, page.background & 15);
            if kind == CellFile::Koala { b.koala() } else { b.advanced_art_studio() }
        }
        CellFile::Sc2 => Some(msx_bytes(index, normal)),
    };
    bytes.ok_or_else(|| tr("This picture can't be made into that file.").to_string())
}

/// The machine's preset a file is a picture of, by its name and bytes.
fn format_of(name: &str, bytes: &[u8]) -> Option<&'static str> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    if let Some(l) = c64_kind(bytes) {
        return Some(if l.multicolour { "c64-multicolour" } else { "c64-hires" });
    }
    let plus3 = bytes.starts_with(b"PLUS3DOS") && bytes.len() >= 128 + 6144;
    let data = if plus3 { &bytes[128..] } else { bytes };
    match (ext.as_str(), data.len()) {
        ("scr", 6144 | 6912) => Some("zx-spectrum"),
        ("scr", 12288) => Some("zx-timex-hicolour"),
        ("sc2" | "sr2", n) if n >= MSX_HEADER.len() + MSX_VRAM && bytes[0] == 0xFE => Some("msx-screen2"),
        _ => None,
    }
}

/// Whether the bytes are one of these files, and so a picture of a cell machine.
pub fn looks_like(name: &str, bytes: &[u8]) -> bool {
    format_of(name, bytes).is_some()
}

/// A file as a one-layer picture of its machine.
pub fn decode(name: &str, bytes: &[u8]) -> Result<Page, String> {
    let id = format_of(name, bytes).ok_or_else(|| tr("This isn't a picture file of a machine with colours in cells.").to_string())?;
    let mut page = super::editor::new_page(format::preset(id).ok_or_else(|| id.to_string())?);
    let plus3 = bytes.starts_with(b"PLUS3DOS") && bytes.len() >= 128 + 6144;
    let (index, flash, background) = match id {
        "zx-spectrum" => {
            let (i, f) = spectrum_read(if plus3 { &bytes[128..] } else { bytes }, 8);
            (i, Some(f), 0)
        }
        "zx-timex-hicolour" => {
            let (i, f) = spectrum_read(if plus3 { &bytes[128..] } else { bytes }, 1);
            (i, Some(f), 0)
        }
        "msx-screen2" => (msx_read(bytes), None, 0),
        _ => {
            let layout = c64_kind(bytes).ok_or_else(|| id.to_string())?;
            let (i, bg) = c64_read(bytes, &layout);
            (i, None, bg)
        }
    };
    let layer = &mut page.layers[0];
    layer.surface = Surface::Indexed(index);
    layer.mask.fill(255);
    if let Some(f) = flash {
        page.flash = f;
    }
    page.background = background;
    Ok(page)
}

/// A format with cells that these files keep (a picture of anything else can't be saved as them).
pub fn is_machine(format: &Format) -> bool {
    !CellFile::for_format(format.id).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;

    /// A picture of the machine with these pixels in its one layer.
    fn page_of(id: &str, index: Vec<u8>) -> Page {
        let mut p = new_page(format::preset(id).unwrap());
        p.layers[0].surface = Surface::Indexed(index);
        p
    }

    fn seen(p: &Page) -> Vec<u8> {
        flatten::flatten(p).index
    }

    /// Black is 0 and 8 alike, and a cell's black takes its BRIGHT: compare as the screen shows them.
    fn same_look(a: &[u8], b: &[u8], colours: &[[u8; 3]]) {
        assert_eq!(a.len(), b.len());
        for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
            assert_eq!(colours[usize::from(x)], colours[usize::from(y)], "pixel {i}");
        }
    }

    /// A Spectrum picture: cells of two colours, some bright, with known corners.
    fn spectrum_picture(cell_h: usize) -> Vec<u8> {
        let mut v = vec![0u8; 256 * 192];
        for y in 0..192 {
            for x in 0..256 {
                let (cx, cy) = (x / 8, y / cell_h);
                let ink = ((cx + cy) % 7 + 1) as u8;
                let paper = ((cx * 3 + cy) % 8) as u8;
                let bright = (cx + cy) % 3 == 0;
                let off = if bright { 8 } else { 0 };
                v[y * 256 + x] = if (x + y * 3) % 5 < 2 && ink != paper { ink + off } else { paper + off };
            }
        }
        v
    }

    #[test]
    fn a_spectrum_screen_has_the_attribute_byte_the_machine_reads() {
        let mut v = vec![7u8; 256 * 192];
        // Cell 0: ink 2 (red, bright) on paper 5 (cyan, bright), with the top row's first pixel set.
        for y in 0..8 {
            for x in 0..8 {
                v[y * 256 + x] = 13;
            }
        }
        v[0] = 10;
        let mut p = page_of("zx-spectrum", v);
        p.flash[0] = true;
        let scr = encode(&p, CellFile::Scr, "t").unwrap();
        assert_eq!(scr.len(), 6912);
        assert_eq!(scr[0], 0x80);
        assert_eq!(scr[6144], 1 << 7 | 1 << 6 | 5 << 3 | 2);
        // A cell of white alone has black ink beside it, on white paper.
        assert_eq!(scr[6145], 7 << 3);
        assert_eq!(&scr[1..4], &[0, 0, 0]);
    }

    #[test]
    fn a_spectrum_screen_reads_back_as_it_was() {
        let v = spectrum_picture(8);
        let mut p = page_of("zx-spectrum", v.clone());
        p.flash[5] = true;
        let scr = encode(&p, CellFile::Scr, "t").unwrap();
        let back = decode("t.scr", &scr).unwrap();
        assert_eq!(back.format.id, "zx-spectrum");
        same_look(&seen(&back), &v, &crate::retro_convert::SPECTRUM);
        assert!(back.flash[5] && !back.flash[4]);
        // And once more it is the same file.
        assert_eq!(encode(&back, CellFile::Scr, "t").unwrap(), scr);
    }

    #[test]
    fn a_timex_screen_is_twelve_thousand_bytes_with_a_colour_for_each_row() {
        let v = spectrum_picture(1);
        let p = page_of("zx-timex-hicolour", v.clone());
        let scr = encode(&p, CellFile::Scr, "t").unwrap();
        assert_eq!(scr.len(), 12288);
        // The second pixel row's attribute is at the row's place in the bitmap's layout.
        let (ink, paper) = (2u8, 1u8);
        assert_eq!(scr[6144 + row_offset(1)] & 63, paper << 3 | ink);
        let back = decode("t.scr", &scr).unwrap();
        assert_eq!(back.format.id, "zx-timex-hicolour");
        same_look(&seen(&back), &v, &crate::retro_convert::SPECTRUM);
        // The viewer reads the plain Spectrum screen (the Timex one is the same bitmap with other colours).
        let spec = page_of("zx-spectrum", spectrum_picture(8));
        let bytes = encode(&spec, CellFile::Scr, "t").unwrap();
        let shown = crate::pictures::decode(crate::pictures::Format::SpectrumScreen, &bytes).unwrap();
        let flat = flatten::flatten(&spec);
        for (i, c) in flat.rgb.iter().enumerate() {
            assert_eq!(&shown.rgba[i * 4..i * 4 + 3], c, "pixel {i}");
        }
    }

    #[test]
    fn a_tape_holds_the_screen() {
        let p = page_of("zx-spectrum", spectrum_picture(8));
        let scr = encode(&p, CellFile::Scr, "t").unwrap();
        let tap = encode(&p, CellFile::Tap, "pic").unwrap();
        assert!(tap.windows(scr.len()).any(|w| w == scr.as_slice()));
        assert!(tap.windows(3).any(|w| w == b"pic"));
        assert!(encode(&page_of("zx-timex-hicolour", spectrum_picture(1)), CellFile::Tap, "x").is_err());
    }

    /// A C64 hires picture: two colours per 8x8, known.
    fn hires_picture() -> Vec<u8> {
        let mut v = vec![0u8; 320 * 200];
        for y in 0..200 {
            for x in 0..320 {
                let (cx, cy) = (x / 8, y / 8);
                let (a, b) = (((cx + 2 * cy) % 16) as u8, ((cx * 5 + cy + 1) % 16) as u8);
                v[y * 320 + x] = if (x ^ y) & 3 == 0 { a } else { b };
            }
        }
        v
    }

    #[test]
    fn an_art_studio_hires_picture_round_trips() {
        let v = hires_picture();
        let p = page_of("c64-hires", v.clone());
        let file = encode(&p, CellFile::ArtStudio, "t").unwrap();
        assert_eq!(file.len(), 9009);
        assert_eq!(&file[..2], &[0x00, 0x20]);
        let back = decode("t.art", &file).unwrap();
        assert_eq!(back.format.id, "c64-hires");
        assert_eq!(seen(&back), v);
        // The viewer shows the same picture.
        let shown = crate::pictures::decode(crate::pictures::Format::C64, &file).unwrap();
        assert_eq!(shown.rgba, flatten::flatten(&p).rgba(None));
    }

    /// A C64 multicolour picture on background 6: up to three other colours in a cell.
    fn multi_picture() -> Vec<u8> {
        let mut v = vec![6u8; 160 * 200];
        for y in 0..200 {
            for x in 0..160 {
                let (cx, cy) = (x / 4, y / 8);
                let colours = [6u8, (cx % 16) as u8, ((cy + 3) % 16) as u8, ((cx + cy) % 16) as u8];
                let c = colours[(x + y) % 4];
                v[y * 160 + x] = c;
            }
        }
        v
    }

    #[test]
    fn koala_has_its_load_address_and_ends_with_the_background() {
        let v = multi_picture();
        let mut p = page_of("c64-multicolour", v.clone());
        p.background = 6;
        let koa = encode(&p, CellFile::Koala, "t").unwrap();
        assert_eq!(koa.len(), 10003);
        assert_eq!(&koa[..2], &[0x00, 0x60]);
        assert_eq!(koa[10002], 6);
        let back = decode("t.koa", &koa).unwrap();
        assert_eq!((back.format.id, back.background), ("c64-multicolour", 6));
        assert_eq!(seen(&back), v);
        // Limoniter's viewer, which shows each multicolour pixel twice, agrees.
        let shown = crate::pictures::decode(crate::pictures::Format::C64, &koa).unwrap();
        let rgb = flatten::flatten(&p).rgb;
        for y in 0..200 {
            for x in 0..320 {
                assert_eq!(&shown.rgba[(y * 320 + x) * 4..(y * 320 + x) * 4 + 3], &rgb[y * 160 + x / 2], "{x},{y}");
            }
        }
    }

    #[test]
    fn advanced_art_studio_is_the_multicolour_art_studio_file() {
        let v = multi_picture();
        let mut p = page_of("c64-multicolour", v.clone());
        p.background = 6;
        let file = encode(&p, CellFile::AdvancedArtStudio, "t").unwrap();
        assert_eq!((file.len(), file[9003]), (10018, 6));
        let back = decode("t.ocp", &file).unwrap();
        assert_eq!((seen(&back), back.background), (v, 6));
        // Hires files are for the hires machine only.
        assert!(encode(&p, CellFile::ArtStudio, "t").is_err());
    }

    #[test]
    fn a_cell_of_one_colour_picks_a_second_for_its_ink() {
        let mut p = page_of("c64-hires", vec![1u8; 320 * 200]);
        let file = encode(&p, CellFile::ArtStudio, "t").unwrap();
        // Paper white, ink black; no pixels set.
        assert_eq!(file[8002], 0x01);
        assert!(file[2..8002].iter().all(|&b| b == 0));
        p.layers[0].surface = Surface::Indexed(vec![6u8; 320 * 200]);
        assert_eq!(encode(&p, CellFile::ArtStudio, "t").unwrap()[8002], 0x16);
    }

    #[test]
    fn a_msx_screen_is_a_bsave_of_the_video_memory() {
        let mut v = vec![4u8; 256 * 192];
        for y in 0..192 {
            for x in 0..256 {
                let (cx, cy) = (x / 8, y);
                let (a, b) = (((cx + cy) % 14 + 2) as u8, ((cx * 3 + cy) % 14 + 2) as u8);
                v[y * 256 + x] = if x % 3 == 0 { a } else { b };
            }
        }
        let p = page_of("msx-screen2", v.clone());
        let file = encode(&p, CellFile::Sc2, "t").unwrap();
        assert_eq!(file.len(), 7 + 0x3800);
        assert_eq!(&file[..7], &[0xFE, 0, 0, 0xFF, 0x37, 0, 0]);
        // Row 0, cell 0: x%3==0 pixels are the foreground (a = 2) over the background b = 2: one colour...
        let back = decode("t.sc2", &file).unwrap();
        assert_eq!(back.format.id, "msx-screen2");
        assert_eq!(seen(&back), v);
        // The name table counts up so that each third of the screen has its own patterns.
        assert_eq!(file[7 + 0x1800 + 300], (300 & 255) as u8);
    }

    #[test]
    fn a_cell_with_too_many_colours_keeps_the_most_used() {
        let mut v = vec![1u8; 256 * 192];
        v[..8].fill(4);
        v[7] = 5;
        let p = page_of("zx-spectrum", v);
        let scr = encode(&p, CellFile::Scr, "t").unwrap();
        // Blue is the paper (most used); green is the ink; the cyan-ish stray goes to the nearer.
        assert_eq!(scr[6144] & 63, 1 << 3 | 4);
    }

    #[test]
    fn names_and_contents_tell_the_files_apart() {
        assert_eq!(CellFile::of_name("a.scr", "zx-spectrum"), Some(CellFile::Scr));
        assert_eq!(CellFile::of_name("a.KOA", "c64-multicolour"), Some(CellFile::Koala));
        assert_eq!(CellFile::of_name("a.koa", "c64-hires"), None);
        assert_eq!(CellFile::of_name("a.aas", "c64-hires"), Some(CellFile::ArtStudio));
        assert!(!looks_like("a.scr", &[0; 100]));
        assert!(looks_like("a.scr", &[0; 6912]) && looks_like("a.scr", &[0; 12288]));
        assert!(decode("a.scr", &[0; 100]).is_err());
        // A plain bitmap shows black on white.
        let page = decode("a.scr", &[0xFFu8; 6144]).unwrap();
        assert!(seen(&page).iter().all(|&i| i == 0));
    }

    /// With the colours in order, the lower colour number is the PAPER in every cell, whichever fills more of it; the
    /// Spectrum, the C64's hires and the MSX alike, and a cell of one colour too.
    #[test]
    fn normalised_cells_have_the_lower_colour_as_paper_everywhere() {
        // Spectrum: cell 0 mostly white with some black, cell 1 mostly black with some white, cell 2 white alone.
        let mut v = vec![0u8; 256 * 192];
        for y in 0..8 {
            for x in 0..24 {
                v[y * 256 + x] = match x / 8 {
                    0 => if x == 0 { 0 } else { 7 },
                    1 => if x == 8 { 7 } else { 0 },
                    _ => 7,
                };
            }
        }
        let mut p = page_of("zx-spectrum", v.clone());
        let plain = encode(&p, CellFile::Scr, "t").unwrap();
        assert_eq!((plain[6144] & 63, plain[6145] & 63), (7 << 3, 7), "by how much each fills: the two cells disagree");
        p.format.cells.as_mut().unwrap().normal_order = true;
        let scr = encode(&p, CellFile::Scr, "t").unwrap();
        assert_eq!((scr[6144] & 63, scr[6145] & 63, scr[6146] & 63), (7, 7, 7), "black PAPER, white INK in all three");
        assert_eq!((scr[0], scr[1], scr[2]), (0x7F, 0x80, 0xFF), "white is the set bits");
        same_look(&seen(&decode("t.scr", &scr).unwrap()), &v, &crate::retro_convert::SPECTRUM);

        // The C64's hires: the screen RAM's low nibble (the clear bits) is the lower colour.
        let mut v = vec![6u8; 320 * 200];
        for y in 0..8 {
            for x in 0..8 {
                v[y * 320 + x] = if x == 0 { 1 } else { 6 };
            }
        }
        let mut p = page_of("c64-hires", v);
        p.format.cells.as_mut().unwrap().normal_order = true;
        let (_, screen) = c64_hires_cells(&flatten::flatten(&p).index, true);
        assert_eq!(screen[0], 6 << 4 | 1, "white (1) is the clear bits though blue (6) fills the cell");

        // The MSX: each 8x1 row's background nibble is the lower colour.
        let mut v = vec![4u8; 256 * 192];
        v[..8].copy_from_slice(&[15, 15, 15, 15, 15, 15, 15, 4]);
        let mut p = page_of("msx-screen2", v);
        p.format.cells.as_mut().unwrap().normal_order = true;
        let sc2 = encode(&p, CellFile::Sc2, "t").unwrap();
        let at = MSX_HEADER.len();
        assert_eq!((sc2[at], sc2[at + 0x2000]), (0b1111_1110, 15 << 4 | 4));
    }
}

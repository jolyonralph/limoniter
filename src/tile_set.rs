//! Tile sets: a tile map's characters and tiles without its map, saved and loaded on their own.
//!
//! A tile set is saved as Limoniter's own tile set file (`.lts`: the tile map's text form, described at
//! `tile_map::Project::to_text`, with "limoniter-tileset" at the top, its size and counts recorded, and no map), as
//! a PNG sheet of its tiles in a grid, or as the characters' raw bytes (`.bin`, `.chr`, or the C64's `.64c` with a
//! load address of $2000 in front). It's loaded from any of those, and from the tiles of another `.ltm` or `.ctm`.
//!
//! What's loaded is compared with the map it goes into (tile size, mode, colouring, palette): each difference is
//! said, and loading anyway converts it, splitting bigger tiles into the map's size or grouping single characters
//! into tiles, and drawing tiles of another mode or palette in the map's colours by its rules. It then replaces the
//! map's tile set, or is added after the last tile used, its characters and tiles renumbered.

use crate::i18n::{tf, tr};
use crate::paint::page::{Ink, Page};
use crate::tile_map::{CHAR, Char, Mode, Project, Tile};

/// Where a raw C64 character set (`.64c`) loads.
pub const C64_LOAD_ADDRESS: u16 = 0x2000;

/// A tile set as read from a file, before it's fitted to a map.
#[derive(Clone, Debug)]
pub enum Source {
    /// A tile set or tile map file of Limoniter's or CharPad's, with its size, mode and colours recorded.
    Recorded(Project),
    /// A picture of tiles in a grid (colours, and how solid each pixel is).
    Sheet { width: usize, height: usize, rgb: Vec<[u8; 3]>, alpha: Vec<u8> },
    /// Characters' bytes, taken to be in the map's mode.
    Raw(Vec<u8>),
}

/// What kind of tile set file a name is, by its ending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Lts,
    Png,
    /// Raw characters; true for the C64's `.64c` with its load address.
    Raw(bool),
    /// A tile map (`.ltm`) or CharPad project (`.ctm`), whose tile set is taken.
    TileMap,
}

impl Kind {
    pub fn of(path: &std::path::Path) -> Option<Kind> {
        let ending = path.extension()?.to_string_lossy().to_lowercase();
        Some(match ending.as_str() {
            "lts" => Kind::Lts,
            "png" => Kind::Png,
            "bin" | "chr" | "raw" => Kind::Raw(false),
            "64c" => Kind::Raw(true),
            "ltm" | "ctm" => Kind::TileMap,
            _ => return None,
        })
    }
}

/// The tile set file: the tile map's own text without the map, its sizes and counts recorded.
pub fn to_text(p: &Project) -> String {
    let mut set = p.clone();
    set.layers.clear();
    let text = set.to_text();
    let mut out = String::from("limoniter-tileset 1\n");
    for line in text.lines().skip(1) {
        // The map's size, its layers and CharPad's settings are the map's, not the set's.
        if line.starts_with("map-size") || line.starts_with("layer") || line.starts_with("charpad") {
            continue;
        }
        if line.starts_with("tile-size") {
            out.push_str(&format!("char-size {CHAR} {CHAR}\n"));
            out.push_str(line);
            out.push('\n');
            out.push_str(&format!("count {} {}\n", p.tiles.len(), p.chars.len()));
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// A tile set file read back (as a tile map with a map of one place).
pub fn from_text(text: &str) -> Result<Project, String> {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("");
    if !first.starts_with("limoniter-tileset") {
        return Err(tr("It isn't a Limoniter tile set: those start \"limoniter-tileset\".").to_string());
    }
    Project::from_text(&text.replacen("limoniter-tileset", "limoniter-tilemap", 1))
}

/// A tile set read from a file's bytes, by the kind of file.
pub fn read(kind: Kind, bytes: &[u8]) -> Result<Source, String> {
    Ok(match kind {
        Kind::Lts => Source::Recorded(from_text(&String::from_utf8_lossy(bytes))?),
        Kind::TileMap if bytes.starts_with(b"CTM") => Source::Recorded(crate::tile_ctm::read(bytes)?.0),
        Kind::TileMap => Source::Recorded(Project::from_text(&String::from_utf8_lossy(bytes))?),
        Kind::Png => {
            let page = crate::paint::files::load_png(bytes)?;
            let flat = crate::paint::flatten::flatten(&page);
            Source::Sheet { width: page.width, height: page.height, rgb: flat.rgb, alpha: flat.alpha }
        }
        Kind::Raw(c64) => {
            let skip = if c64 { 2.min(bytes.len()) } else { 0 };
            Source::Raw(bytes[skip..].to_vec())
        }
    })
}

/// The tile size a source records (in characters), if it does: raw characters and pictures don't.
pub fn recorded_size(source: &Source) -> Option<(usize, usize)> {
    match source {
        Source::Recorded(p) => Some(p.tile_size),
        _ => None,
    }
}

/// The tile set as a tile map of `tile_size` tiles: raw characters in the map's mode and colours, grouped into tiles
/// in turn. None for a picture.
fn as_project(source: &Source, map: &Project, tile_size: (usize, usize)) -> Option<Project> {
    match source {
        Source::Recorded(p) => Some(p.clone()),
        Source::Raw(bytes) => {
            let size = map.mode.char_bytes().max(1);
            let chars: Vec<Char> = bytes.chunks(size).map(|b| Char { pixels: crate::tile_map::decode_char(b, map.mode), colours: map.colours, material: 0 }).collect();
            let n = tile_size.0 * tile_size.1;
            let tiles = (0..chars.len().div_ceil(n)).map(|k| Tile { cells: (0..n).map(|j| (k * n + j).min(chars.len().saturating_sub(1)) as u16).collect(), colours: map.colours, tag: 0, name: String::new() }).collect();
            Some(Project { chars, tiles, tile_size, layers: Vec::new(), ..map.clone() })
        }
        Source::Sheet { .. } => None,
    }
}

/// Whether a tile set's characters show as they would in the map: the same mode, colouring and palette.
fn same_look(set: &Project, map: &Project) -> bool {
    set.mode == map.mode && set.colouring == map.colouring && (!matches!(map.mode, Mode::Bits(..)) || set.palette == map.palette)
}

/// Each way a tile set differs from what the map expects, in words. `tile_size` is the size it's taken as.
pub fn differences(source: &Source, map: &Project, tile_size: (usize, usize)) -> Vec<String> {
    let mut out = Vec::new();
    if tile_size != map.tile_size {
        let ((a, b), (c, d)) = (tile_size, map.tile_size);
        out.push(tf!("The tile set's tiles are {a}\u{D7}{b} characters; this map's are {c}\u{D7}{d}. They're cut or put together to fit."));
    }
    match source {
        Source::Recorded(set) => {
            if set.mode != map.mode {
                out.push(tf!("The tile set is drawn in {}; this map in {}. Its tiles are drawn again in the map's colours.", tr(set.mode.name()), tr(map.mode.name())));
            } else if set.colouring != map.colouring {
                out.push(tf!("The tile set's colours are \u{201C}{}\u{201D}; this map's are \u{201C}{}\u{201D}. Its tiles are drawn again in the map's colours.", tr(set.colouring.name()), tr(map.colouring.name())));
            } else if matches!(map.mode, Mode::Bits(..)) && set.palette != map.palette {
                out.push(tr("The tile set has a palette of its own, not this map's: its colours are matched to the map's palette.").to_string());
            }
        }
        Source::Sheet { width, height, rgb, alpha } => {
            let (tw, th) = (tile_size.0 * CHAR, tile_size.1 * CHAR);
            if width % tw != 0 || height % th != 0 {
                out.push(tf!("The picture is {width}\u{D7}{height} pixels, not a whole number of tiles: the part tiles at its edges are filled out with the background."));
            }
            let palette = crate::paint::page::tile_format(map).palette;
            if rgb.iter().zip(alpha).any(|(c, a)| *a > 0 && !palette.contains(c)) {
                out.push(tr("Some of the picture's colours aren't the map's: they're matched to the nearest, by the map's colour rules.").to_string());
            }
        }
        Source::Raw(bytes) => {
            let size = map.mode.char_bytes();
            if size > 0 && bytes.len() % size != 0 {
                out.push(tf!("The file's {} bytes aren't a whole number of characters of {size} bytes: the last is filled out with 0.", bytes.len()));
            }
        }
    }
    out
}

/// A tile's pixels as colours, across then down; None where nothing shows.
type Picture = Vec<Option<[u8; 3]>>;

/// The tile set fitted to the map: characters and tiles in the map's mode, colours and tile size.
pub fn convert(source: &Source, map: &Project, tile_size: (usize, usize)) -> Result<(Vec<Char>, Vec<Tile>), String> {
    let (tw, th) = map.tile_size;
    if let Some(set) = as_project(source, map, tile_size) {
        if set.tiles.is_empty() || set.chars.is_empty() {
            return Err(tr("There are no tiles in it.").to_string());
        }
        if same_look(&set, map) {
            return Ok(recut(&set, map.tile_size));
        }
        // Drawn again: each tile as it shows, cut to the map's size.
        let pictures: Vec<Picture> = (0..set.tiles.len()).map(|t| set.tile_rgba(t).into_iter().map(|c| (c.a() > 0).then(|| [c.r(), c.g(), c.b()])).collect()).collect();
        let pieces = cut_pictures(&pictures, (set.tile_size.0 * CHAR, set.tile_size.1 * CHAR), (tw * CHAR, th * CHAR));
        return draw_into(map, &pieces);
    }
    let Source::Sheet { width, height, rgb, alpha } = source else { return Err(String::new()) };
    let (aw, ah) = (tile_size.0 * CHAR, tile_size.1 * CHAR);
    let (cols, rows) = (width.div_ceil(aw), height.div_ceil(ah));
    let mut pictures = Vec::new();
    for ty in 0..rows {
        for tx in 0..cols {
            pictures.push(
                (0..aw * ah)
                    .map(|i| {
                        let (x, y) = (tx * aw + i % aw, ty * ah + i / aw);
                        (x < *width && y < *height && alpha[y * width + x] > 0).then(|| rgb[y * width + x])
                    })
                    .collect(),
            );
        }
    }
    if pictures.is_empty() {
        return Err(tr("There are no tiles in it.").to_string());
    }
    let pieces = cut_pictures(&pictures, (aw, ah), (tw * CHAR, th * CHAR));
    draw_into(map, &pieces)
}

/// Tiles of one size cut into (or put together as) tiles of another, by their characters: a bigger tile becomes
/// the pieces it holds, across then down, filled out with a blank character; smaller ones that go into the size a
/// whole number of times are put together in turn.
fn recut(set: &Project, size: (usize, usize)) -> (Vec<Char>, Vec<Tile>) {
    let mut chars = set.chars.clone();
    if set.tile_size == size {
        return (chars, set.tiles.clone());
    }
    let (tw, th) = size;
    let (sw, sh) = set.tile_size;
    let blank = match chars.iter().position(|c| c.pixels == [0; 64]) {
        Some(b) => b as u16,
        None => {
            chars.push(Char { pixels: [0; 64], colours: set.colours, material: 0 });
            (chars.len() - 1) as u16
        }
    };
    let mut tiles = Vec::new();
    if sw <= tw && sh <= th && tw % sw == 0 && th % sh == 0 {
        // Smaller tiles put together, in turn, across then down.
        let (across, down) = (tw / sw, th / sh);
        for group in set.tiles.chunks(across * down) {
            let cells = (0..tw * th)
                .map(|i| {
                    let (x, y) = (i % tw, i / tw);
                    let k = (y / sh) * across + x / sw;
                    group.get(k).and_then(|t| t.cells.get((y % sh) * sw + x % sw)).copied().unwrap_or(blank)
                })
                .collect();
            tiles.push(Tile { cells, colours: group[0].colours, tag: group[0].tag, name: String::new() });
        }
    } else {
        for tile in &set.tiles {
            for py in 0..sh.div_ceil(th) {
                for px in 0..sw.div_ceil(tw) {
                    let cells = (0..tw * th)
                        .map(|i| {
                            let (x, y) = (px * tw + i % tw, py * th + i / tw);
                            if x < sw && y < sh { tile.cells.get(y * sw + x).copied().unwrap_or(blank) } else { blank }
                        })
                        .collect();
                    tiles.push(Tile { cells, colours: tile.colours, tag: tile.tag, name: String::new() });
                }
            }
        }
    }
    (chars, tiles)
}

/// Pictures of tiles of one size (in pixels) cut into pictures of another: a bigger one into the pieces it holds,
/// smaller ones put together in turn, across then down.
fn cut_pictures(pictures: &[Picture], (sw, sh): (usize, usize), (tw, th): (usize, usize)) -> Vec<Picture> {
    if (sw, sh) == (tw, th) {
        return pictures.to_vec();
    }
    if sw <= tw && sh <= th && tw % sw == 0 && th % sh == 0 {
        let (across, down) = (tw / sw, th / sh);
        return pictures
            .chunks(across * down)
            .map(|group| {
                (0..tw * th)
                    .map(|i| {
                        let (x, y) = (i % tw, i / tw);
                        let k = (y / sh) * across + x / sw;
                        group.get(k).and_then(|p| p[(y % sh) * sw + x % sw])
                    })
                    .collect()
            })
            .collect();
    }
    let mut out = Vec::new();
    for p in pictures {
        for py in 0..sh.div_ceil(th) {
            for px in 0..sw.div_ceil(tw) {
                out.push(
                    (0..tw * th)
                        .map(|i| {
                            let (x, y) = (px * tw + i % tw, py * th + i / tw);
                            if x < sw && y < sh { p[y * sw + x] } else { None }
                        })
                        .collect(),
                );
            }
        }
    }
    out
}

/// Pictures of tiles, each the map's tile size, made into characters and tiles of the map's mode by painting them
/// on a tile map page of their own, so that the map's colour rules apply as they do to anything painted.
fn draw_into(map: &Project, pieces: &[Picture]) -> Result<(Vec<Char>, Vec<Tile>), String> {
    let (tw, th) = map.tile_size;
    let n = tw * th;
    let count = pieces.len();
    if count * n > 65536 {
        return Err(tf!("It would take {} characters, more than a tile map can have.", count * n));
    }
    let cols = count.clamp(1, 16);
    let rows = count.div_ceil(cols).max(1);
    let blank = Char { pixels: [0; 64], colours: map.colours, material: 0 };
    let mut p = Project {
        chars: vec![blank; count * n],
        tiles: (0..count).map(|k| Tile { cells: (0..n).map(|j| (k * n + j) as u16).collect(), colours: map.colours, tag: 0, name: String::new() }).collect(),
        map_size: (cols, rows),
        layers: Vec::new(),
        ..map.clone()
    };
    p.layers.push(crate::tile_map::Layer { name: String::new(), cells: (0..cols * rows).map(|k| k.min(count - 1) as u16).collect(), shown: true });
    let mut page = Page::from_tile_map_colours(p);
    let (pw, ph) = (tw * CHAR, th * CHAR);
    page.stroke("Load tile set", |page| {
        for (k, piece) in pieces.iter().enumerate() {
            let (ox, oy) = ((k % cols) * pw, (k / cols) * ph);
            for (i, c) in piece.iter().enumerate() {
                let (x, y) = ((ox + i % pw) as i32, (oy + i / pw) as i32);
                match c {
                    Some(rgb) => {
                        page.plot(x, y, Ink::Rgb(*rgb));
                    }
                    None => {
                        page.erase(x, y);
                    }
                }
            }
        }
    });
    let done = page.tile_map().map(|t| t.project.clone()).ok_or_else(String::new)?;
    Ok((done.chars, done.tiles.into_iter().take(count).collect()))
}

/// Whether a tile shows nothing: all its characters blank.
fn blank_tile(p: &Project, t: usize) -> bool {
    p.tiles[t].cells.iter().all(|&c| p.chars.get(usize::from(c)).is_none_or(|ch| ch.pixels == [0; 64]))
}

/// The most tiles a tile map takes.
const MOST_TILES: usize = 65536;

/// The characters and tiles put into the map: in place of its own (`add` false; places with tiles past the new
/// ones are given tile 0), or after the last tile it uses or has drawn on, the new characters after the last
/// character those use, renumbered to match (and the tiles after made blank, as many as there were). Refused,
/// changing nothing, if they don't fit. Says what was done.
pub fn apply(map: &mut Project, chars: Vec<Char>, tiles: Vec<Tile>, add: bool) -> Result<String, String> {
    let limit = map.char_limit();
    if !add {
        if chars.len() > limit {
            return Err(tf!("The tile set has {} characters; this map's mode holds {limit}.", chars.len()));
        }
        if tiles.len() > MOST_TILES {
            return Err(tf!("The tile set has {} tiles, more than a tile map can have.", tiles.len()));
        }
        let count = tiles.len();
        map.chars = chars;
        map.tiles = tiles;
        let mut cleared = 0;
        for layer in &mut map.layers {
            for cell in &mut layer.cells {
                if usize::from(*cell) >= count {
                    *cell = 0;
                    cleared += 1;
                }
            }
        }
        return Ok(if cleared > 0 { tf!("Tile set loaded: {count} tiles. {cleared} places of the map had tiles past those, and now have tile 0.") } else { tf!("Tile set loaded: {count} tiles.") });
    }
    let mut last = 0;
    for layer in &map.layers {
        for &t in &layer.cells {
            last = last.max(usize::from(t));
        }
    }
    if let Some(drawn) = (0..map.tiles.len()).rev().find(|&t| !blank_tile(map, t)) {
        last = last.max(drawn);
    }
    let last = last.min(map.tiles.len().saturating_sub(1));
    let first_char = map.tiles[..=last].iter().flat_map(|t| t.cells.iter()).map(|&c| usize::from(c) + 1).max().unwrap_or(1).min(map.chars.len());
    if first_char + chars.len() > limit {
        return Err(tf!("There's room for {} more characters after those the map's tiles use, and the tile set has {}.", limit.saturating_sub(first_char), chars.len()));
    }
    if last + 1 + tiles.len() > MOST_TILES {
        return Err(tf!("The tile set has {} tiles, more than there's room for after the map's.", tiles.len()));
    }
    let old = map.tiles.len();
    map.chars.truncate(first_char);
    map.chars.extend(chars);
    map.tiles.truncate(last + 1);
    let first_tile = map.tiles.len();
    let added = tiles.len();
    map.tiles.extend(tiles.into_iter().map(|mut t| {
        for c in &mut t.cells {
            *c += first_char as u16;
        }
        t
    }));
    while map.tiles.len() < old {
        map.tiles.push(map.blank_tile());
    }
    Ok(tf!("{added} tiles added, from tile {first_tile}, and their characters from character {first_char}."))
}

/// The tile set as a picture: its tiles in a grid, 16 across (fewer if there are fewer).
pub fn sheet(p: &Project) -> Page {
    let count = p.tiles.len().max(1);
    let cols = count.min(16);
    let rows = count.div_ceil(cols);
    let mut set = p.clone();
    set.map_size = (cols, rows);
    set.layers = vec![crate::tile_map::Layer { name: String::new(), cells: (0..cols * rows).map(|k| if k < count { k as u16 } else { 0 }).collect(), shown: true }];
    // Places past the last tile show nothing: a blank tile of their own.
    if cols * rows > count {
        set.tiles.push(Tile { cells: vec![0; p.tile_size.0 * p.tile_size.1], colours: p.colours, tag: 0, name: String::new() });
        if !set.chars.iter().any(|c| c.pixels == [0; 64]) {
            set.chars.push(Char { pixels: [0; 64], colours: p.colours, material: 0 });
        }
        let blank = set.chars.iter().position(|c| c.pixels == [0; 64]).unwrap_or(0) as u16;
        let last = set.tiles.len() - 1;
        set.tiles[last].cells.fill(blank);
        set.layers[0].cells[count..].fill(last as u16);
    }
    Page::from_tile_map_colours(set)
}

/// The characters' bytes as the machine keeps them: for `.64c`, with the C64's load address in front.
pub fn raw_bytes(p: &Project, c64: bool) -> Vec<u8> {
    let mut out = if c64 { C64_LOAD_ADDRESS.to_le_bytes().to_vec() } else { Vec::new() };
    for c in &p.chars {
        out.extend(crate::tile_map::encode_char(&c.pixels, p.mode));
    }
    out
}

/// The bytes of a tile set file of this kind.
pub fn file_bytes(p: &Project, kind: Kind) -> Result<Vec<u8>, String> {
    match kind {
        Kind::Lts => Ok(to_text(p).into_bytes()),
        Kind::Png => crate::paint::files::png_bytes(&sheet(p)),
        Kind::Raw(c64) => Ok(raw_bytes(p, c64)),
        Kind::TileMap => Err(tr("A tile set is saved as a tile set (.lts), a PNG sheet or raw characters (.bin, .64c).").to_string()),
    }
}

#[cfg(test)]
#[path = "tile_set_tests.rs"]
mod tests;

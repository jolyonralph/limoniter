//! A picture backed by a tile map: the tile map (`tile_map::Project`, its characters, tiles and map layers) is what
//! the picture is, and the page's layers show it, each map layer drawn from its tiles as a layer of its own (layer 0
//! at the bottom; tile 0 on the layers above it lets those below show through, as the tile map editor has it).
//!
//! On the C64's and the Spectrum's modes the page is painted with the mode's pens (the bit values a character's
//! pixels hold: the C64 multicolour's 00 Background, 01 Multicolour 1, 10 Multicolour 2 and 11 Character colour; the
//! Spectrum's PAPER and INK) rather than colours: the layers hold pens, the palette is the pens (shown in the colours
//! they have in the character under the mouse), and each pixel is shown in the colour its pen has in its own
//! character. Painting writes pens into the characters; nothing is matched to a colour or recoloured, and the pens'
//! colours are set only in the Tiles panel's Colours. The modes of so many bits paint their palette's entries,
//! which are their pens. (A page of colours, read back by the colour rules below, is still made for loading a
//! picture as tiles and for saving the map as a picture.)
//!
//! Paint's tools paint on the shown layer as on any picture. When a stroke ends, what it painted is read back into
//! the characters under it: into the character itself, so every place using it changes (CharPad's way), or, with
//! "Change shared tiles everywhere" off, into new characters and a new tile given first to the places painted. The
//! machine's colour rules apply as the tile map editor applies them: a colour a character can't show is given to the
//! colour of its own (the stroke wins, as Paint's cell rules have it) when it has colours of its own, or is painted
//! as the nearest colour it can show. The layers are then drawn again from the tile map, and the step undone is the
//! whole tile map before and after, so characters, tiles and map come back together.

use super::*;
use crate::table_gen::Form;
use crate::tile_map::{Area, Block as MapBlock, CHAR, Colouring, Colours, Mode, Part, Project};

/// What the mouse does on the map, when it isn't painting pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapTool {
    /// Puts the chosen tile (or the block copied) down where it is pressed and dragged.
    Place,
    /// Fills the places joined to the one clicked that hold its tile.
    Fill,
    /// Takes up the tile clicked, to place.
    Pick,
    /// Drag across the map to choose a block, to copy or clear.
    Select,
}

impl MapTool {
    pub const ALL: [MapTool; 4] = [MapTool::Place, MapTool::Fill, MapTool::Pick, MapTool::Select];

    pub fn name(self) -> &'static str {
        match self {
            MapTool::Place => "Place",
            MapTool::Fill => "Fill",
            MapTool::Pick => "Pick",
            MapTool::Select => "Select",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            MapTool::Place => "The left button places the chosen tile (or the block copied); the right picks up the tile under it",
            MapTool::Fill => "Fills the places joined to the one clicked that hold its tile",
            MapTool::Pick => "Click the map to take up the tile there",
            MapTool::Select => "Drag across the map, then copy or clear the block",
        }
    }
}

/// How a tile is turned over or round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileTurn {
    FlipAcross,
    FlipDown,
    Rotate,
    Invert,
}

/// The tile map a page shows, and the Tiles panel's choices.
#[derive(Clone, Debug)]
pub struct TileMap {
    pub project: Project,
    /// Painting on a tile used in several places changes it everywhere (on), or gives the places painted their own
    /// characters and tile first (off).
    pub shared: bool,
    /// The tile chosen, to place.
    pub tile: usize,
    /// The character chosen (the chosen tile's first, or one clicked in the Tiles panel), whose colours are set
    /// when each character has its own.
    pub char: usize,
    /// The map tool in hand, or none while Paint's own tools paint pixels.
    pub tool: Option<MapTool>,
    /// What placing puts down: the chosen tile, or a block copied from the map.
    pub brush: MapBlock,
    /// The block of the map chosen with Select, in tiles.
    pub selection: Option<Area>,
    /// The CharPad version a .ctm is saved as (the one it was opened from).
    pub ctm_version: u8,
    /// What the source and binary files are labelled.
    pub label: String,
    pub parts: Vec<Part>,
    pub form: Form,
    pub big_endian: bool,
    /// The tile map as a drag of the Place tool found it, to make the drag one step.
    drag: Option<Box<Project>>,
    /// Where a Select drag started, in tiles.
    select_from: Option<(usize, usize)>,
    /// The tile map as the open stroke found it, while the stroke is shown read into it (see `Page::tile_preview`).
    stroke_from: Option<Box<Project>>,
    /// The layers hold pens (the C64's and Spectrum's modes on a page to paint), not colours.
    pub pens: bool,
    /// The machine's colours, which the pens show in.
    machine: Vec<[u8; 3]>,
}

impl TileMap {
    pub fn new(project: Project) -> TileMap {
        let form = if project.mode.c64() { Form::Acme } else { Form::Z80 };
        let tile = 1.min(project.tiles.len().saturating_sub(1));
        let char = project.tile_char(tile, 0);
        let pens = !matches!(project.mode, Mode::Bits(..));
        let machine = tile_format(&project).palette;
        TileMap {
            project,
            shared: true,
            tile,
            char,
            tool: None,
            brush: MapBlock::one(tile as u16),
            selection: None,
            ctm_version: 9,
            label: "level".into(),
            parts: vec![Part::Chars, Part::Tiles, Part::Colours, Part::Map],
            form,
            big_endian: false,
            drag: None,
            select_from: None,
            stroke_from: None,
            pens,
            machine,
        }
    }

    /// The tile chosen, to place.
    pub fn choose(&mut self, tile: usize) {
        self.tile = tile.min(self.project.tiles.len().saturating_sub(1));
        self.brush = MapBlock::one(self.tile as u16);
        self.char = self.project.tile_char(self.tile, 0);
    }

    /// The tile (and character) painted on, chosen so that the Tiles panel shows and sets their colours. A block
    /// copied to place stays the brush; a single tile becomes this one.
    pub fn choose_painted(&mut self, tile: usize, char: usize) {
        self.tile = tile.min(self.project.tiles.len().saturating_sub(1));
        self.char = char.min(self.project.chars.len().saturating_sub(1));
        if self.brush.cells.len() == 1 {
            self.brush = MapBlock::one(self.tile as u16);
        }
    }

    /// The colours set by the Tiles panel's own colour, as colouring is: the same everywhere, the chosen tile's,
    /// or the chosen character's.
    pub fn own_colours(&self) -> Colours {
        let p = &self.project;
        match p.colouring {
            Colouring::Project => p.colours,
            Colouring::Tile => p.tiles.get(self.tile).map_or(p.colours, |t| t.colours),
            Colouring::Char => p.chars.get(self.char).map_or(p.colours, |c| c.colours),
        }
    }

    /// Sets a character's own colours (when each character has its own): every tile using it shows them.
    pub fn set_char_colours(&mut self, char: usize, colours: Colours) {
        if let Some(c) = self.project.chars.get_mut(char) {
            c.colours = colours;
        }
    }

    /// Sets those colours (see `own_colours`).
    pub fn set_own_colours(&mut self, colours: Colours) {
        let p = &mut self.project;
        match p.colouring {
            Colouring::Project => p.colours = colours,
            Colouring::Tile => {
                if let Some(t) = p.tiles.get_mut(self.tile) {
                    t.colours = colours;
                }
            }
            Colouring::Char => {
                if let Some(c) = p.chars.get_mut(self.char) {
                    c.colours = colours;
                }
            }
        }
    }

    /// The machine colour (an index of the machine's colours) a pen shows in at a page pixel of a layer: in the
    /// colours of the character there.
    pub fn pen_colour_at(&self, layer: usize, x: i32, y: i32, pen: u8) -> Option<u8> {
        let (_, t, c) = self.under(layer, x, y)?;
        Some(pen_colour(&self.project, pen, self.project.colours_for(t, c), c))
    }

    /// The pens' colours in a tile's character: what the palette shows while the mouse is over it.
    pub fn pen_colours(&self, tile: usize, char: usize) -> Vec<[u8; 3]> {
        let p = &self.project;
        let colours = p.colours_for(tile, char);
        (0..pen_count(p.mode)).map(|pen| self.machine.get(usize::from(pen_colour(p, pen as u8, colours, char))).copied().unwrap_or([0, 0, 0])).collect()
    }

    /// Why a pen isn't one a character can show, if it isn't: in multicolour text, a character with Multicolour off
    /// is hires, and shows only Background and Character colour.
    pub fn pen_unused(&self, tile: usize, char: usize, pen: u8) -> Option<String> {
        let p = &self.project;
        (p.mode == Mode::C64Multicolour && !p.wide(p.colours_for(tile, char)) && (pen == 1 || pen == 2))
            .then(|| crate::i18n::tf!("Character {char} is hires (Multicolour off): it shows only Background and Character colour"))
    }

    /// How many of the page's pixels across one of the machine's pixels is, at a page pixel of a layer: 2 where a
    /// C64 multicolour character shows its pixels twice as wide (the page keeps eight to a character), else 1.
    pub fn pixel_width_at(&self, layer: usize, x: i32, y: i32) -> i32 {
        match self.under(layer, x, y) {
            Some((_, t, c)) if self.project.wide(self.project.colours_for(t, c)) => 2,
            _ => 1,
        }
    }

    /// The choices kept within the tile map after something's been taken out of it (or an undo).
    fn fit(&mut self) {
        let tiles = self.project.tiles.len();
        self.tile = self.tile.min(tiles.saturating_sub(1));
        self.char = self.char.min(self.project.chars.len().saturating_sub(1));
        if self.brush.cells.iter().any(|c| usize::from(*c) >= tiles) {
            self.brush = MapBlock::one(self.tile as u16);
        }
        let (w, h) = self.project.map_size;
        if self.selection.is_some_and(|(x, y, _, _)| x >= w || y >= h) {
            self.selection = None;
        }
    }

    /// The pixels across and down a tile.
    pub fn tile_pixels(&self) -> (usize, usize) {
        (self.project.tile_size.0 * CHAR, self.project.tile_size.1 * CHAR)
    }

    /// The map place under a page pixel.
    pub fn place_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let (tw, th) = self.tile_pixels();
        let (mw, mh) = self.project.map_size;
        if x < 0 || y < 0 {
            return None;
        }
        let (mx, my) = (x as usize / tw, y as usize / th);
        (mx < mw && my < mh).then_some((mx, my))
    }

    /// A new tile, a copy of the chosen one with characters of its own (copies of the chosen tile's), put in the
    /// first tile no place on the map uses (a blank one first; never tile 0, which is the empty one), and chosen to
    /// place. Gives its number, or why there's no room for it.
    pub fn new_tile(&mut self) -> Result<usize, String> {
        let from = self.tile;
        let p = &mut self.project;
        let n = p.tile_size.0 * p.tile_size.1;
        let mut on_map = vec![false; p.tiles.len()];
        for layer in &p.layers {
            for &t in &layer.cells {
                if let Some(u) = on_map.get_mut(usize::from(t)) {
                    *u = true;
                }
            }
        }
        let unused = |t: usize| t != 0 && t != from && !on_map[t];
        let blank = |t: usize| p.tiles[t].cells.iter().all(|&c| p.chars.get(usize::from(c)).is_none_or(|ch| ch.pixels == [0; 64]));
        let Some(target) = (1..p.tiles.len()).find(|&t| unused(t) && blank(t)).or_else(|| (1..p.tiles.len()).find(|&t| unused(t))) else {
            return Err(crate::i18n::tr("Every tile is used on the map, so there's none free for a new one.").to_string());
        };
        // The characters no other tile uses are free to be the new tile's.
        let mut users = vec![0usize; p.chars.len()];
        for (t, tile) in p.tiles.iter().enumerate() {
            if t != target {
                for &c in &tile.cells {
                    if let Some(u) = users.get_mut(usize::from(c)) {
                        *u += 1;
                    }
                }
            }
        }
        let free: Vec<usize> = (0..p.chars.len()).filter(|&c| users[c] == 0).collect();
        let room = p.char_limit().saturating_sub(p.chars.len());
        if free.len() + room < n {
            return Err(crate::i18n::tf!("A new tile needs {n} characters no other tile uses, and there aren't enough. Tidy may free some."));
        }
        let source = p.tiles[from].clone();
        let mut cells = Vec::with_capacity(n);
        for k in 0..n {
            let copy = p.chars[p.tile_char(from, k).min(p.chars.len() - 1)].clone();
            let c = match free.get(k) {
                Some(&c) => {
                    p.chars[c] = copy;
                    c
                }
                None => {
                    p.chars.push(copy);
                    p.chars.len() - 1
                }
            };
            cells.push(c as u16);
        }
        p.tiles[target] = crate::tile_map::Tile { cells, colours: source.colours, tag: source.tag, name: String::new() };
        self.choose(target);
        self.tool = Some(MapTool::Place);
        Ok(target)
    }

    /// The map layer, place, tile and character under a page pixel, on this layer.
    pub fn under(&self, layer: usize, x: i32, y: i32) -> Option<((usize, usize), usize, usize)> {
        let (mx, my) = self.place_at(x, y)?;
        let layer = layer.min(self.project.layers.len().checked_sub(1)?);
        let t = usize::from(self.project.get(layer, mx, my));
        let (tw, th) = self.project.tile_size;
        let k = ((y as usize / CHAR) % th) * tw + (x as usize / CHAR) % tw;
        Some(((mx, my), t, self.project.tile_char(t, k)))
    }

    /// The tile turned over or round: its characters each turned (each once, however often the tile uses it) and
    /// put in their new places. With shared tiles not changed everywhere, the characters other tiles use are copied
    /// for it first. A tile is only turned a quarter when it's square and none of its characters has wide pixels.
    pub fn turn_tile(&mut self, how: TileTurn) -> bool {
        use crate::pixel_editor::Transform;
        let t = self.tile;
        let (tw, th) = self.project.tile_size;
        let Some(cells) = self.project.tiles.get(t).map(|t| t.cells.clone()) else { return false };
        let wide = |p: &Project, c: u16| p.wide(p.colours_for(t, usize::from(c)));
        if how == TileTurn::Rotate && (tw != th || cells.iter().any(|&c| wide(&self.project, c))) {
            return false;
        }
        if !self.shared {
            own_shared_chars(&mut self.project, t);
        }
        let cells = self.project.tiles[t].cells.clone();
        let transform = match how {
            TileTurn::FlipAcross => Transform::FlipAcross,
            TileTurn::FlipDown => Transform::FlipDown,
            TileTurn::Rotate => Transform::Rotate,
            TileTurn::Invert => Transform::Invert,
        };
        let mut done: Vec<usize> = Vec::new();
        for &c in &cells {
            let shape = shape_of(&self.project, usize::from(c));
            if !done.contains(&shape) {
                let w = wide(&self.project, c);
                self.project.transform_char(shape, transform, w);
                done.push(shape);
            }
        }
        let moved: Vec<u16> = (0..tw * th)
            .map(|i| {
                let (x, y) = (i % tw, i / tw);
                match how {
                    TileTurn::FlipAcross => cells[y * tw + (tw - 1 - x)],
                    TileTurn::FlipDown => cells[(th - 1 - y) * tw + x],
                    TileTurn::Rotate => cells[(tw - 1 - x) * tw + y],
                    TileTurn::Invert => cells[i],
                }
            })
            .collect();
        self.project.tiles[t].cells = moved;
        true
    }
}

/// The character whose pixels a character number shows: in ECM, one of the first 64.
fn shape_of(p: &Project, char: usize) -> usize {
    if p.mode == Mode::C64Ecm { char & 63 } else { char }
}

/// Copies, for a tile, of those of its characters that are used anywhere else (by another tile, or twice in it).
fn own_shared_chars(p: &mut Project, tile: usize) {
    if p.mode == Mode::C64Ecm {
        return;
    }
    let mut uses = vec![0usize; p.chars.len()];
    for t in &p.tiles {
        for c in &t.cells {
            if let Some(u) = uses.get_mut(usize::from(*c)) {
                *u += 1;
            }
        }
    }
    for k in 0..p.tiles[tile].cells.len() {
        let c = usize::from(p.tiles[tile].cells[k]);
        if uses.get(c).copied().unwrap_or(0) > 1 && p.chars.len() < 65536 {
            uses[c] -= 1;
            p.chars.push(p.chars[c].clone());
            uses.push(1);
            p.tiles[tile].cells[k] = (p.chars.len() - 1) as u16;
        }
    }
}

/// The page's palette index a pixel value shows as, in these colours: a C64 colour, a Spectrum colour (8 and up
/// bright), or the value itself for the modes of so many bits.
pub fn pen_index(p: &Project, value: u8, colours: Colours, char: usize) -> u8 {
    let [ram, low, high] = colours;
    let bg = p.backgrounds;
    let c = match p.mode {
        Mode::C64Hires => {
            if value != 0 {
                ram
            } else {
                bg[0]
            }
        }
        Mode::C64Multicolour if ram & 8 != 0 => [bg[0], bg[1], bg[2], ram & 7][usize::from(value & 3)],
        Mode::C64Multicolour => {
            if value != 0 {
                ram & 7
            } else {
                bg[0]
            }
        }
        Mode::C64Ecm => {
            if value != 0 {
                ram
            } else {
                bg[(char >> 6) & 3]
            }
        }
        Mode::C64BitmapHires => {
            if value != 0 {
                high
            } else {
                low
            }
        }
        Mode::C64BitmapMulticolour => [bg[0], high, low, ram][usize::from(value & 3)],
        Mode::Spectrum => {
            let bright = if ram & 0x40 != 0 { 8 } else { 0 };
            return (if value != 0 { ram & 7 } else { (ram >> 3) & 7 }) + bright;
        }
        Mode::Bits(..) => return value,
    };
    c & 15
}

/// The pens a mode paints with: each one's bits, a short name for the toolbox and its full name. None for the modes
/// of so many bits, whose pens are their palette's entries.
pub fn pens_of(mode: Mode) -> &'static [(&'static str, &'static str, &'static str)] {
    match mode {
        Mode::C64Hires => &[("0", "Back", "0 Background ($D021)"), ("1", "Char", "1 Character colour (colour RAM)")],
        Mode::C64Multicolour => &[("00", "Back", "00 Background ($D021)"), ("01", "MC 1", "01 Multicolour 1 ($D022)"), ("10", "MC 2", "10 Multicolour 2 ($D023)"), ("11", "Char", "11 Character colour (colour RAM)")],
        Mode::C64Ecm => &[("0", "Back", "0 Background (one of four, by the character's number)"), ("1", "Fore", "1 Foreground (colour RAM)")],
        Mode::C64BitmapHires => &[("0", "Paper", "0 Paper (screen RAM low nibble)"), ("1", "Ink", "1 Ink (screen RAM high nibble)")],
        Mode::C64BitmapMulticolour => &[("00", "Back", "00 Background ($D021)"), ("01", "Scr hi", "01 Screen RAM high nibble"), ("10", "Scr lo", "10 Screen RAM low nibble"), ("11", "Col RAM", "11 Colour RAM")],
        Mode::Spectrum => &[("0", "PAPER", "0 PAPER (clear bits)"), ("1", "INK", "1 INK (set bits)")],
        Mode::Bits(..) => &[],
    }
}

/// How many pens a mode paints with.
pub fn pen_count(mode: Mode) -> usize {
    match mode {
        Mode::Bits(bits, _) => 1 << bits,
        m => pens_of(m).len(),
    }
}

/// The machine colour a pen shows in, in these colours (a character's): the pens as `pens_of` lists them.
pub fn pen_colour(p: &Project, pen: u8, colours: Colours, char: usize) -> u8 {
    let [ram, low, high] = colours;
    let bg = p.backgrounds;
    let c = match p.mode {
        Mode::C64Hires => [bg[0], ram][usize::from(pen & 1)],
        Mode::C64Multicolour => [bg[0], bg[1], bg[2], ram & 7][usize::from(pen & 3)],
        Mode::C64Ecm => [bg[(char >> 6) & 3], ram][usize::from(pen & 1)],
        Mode::C64BitmapHires => [low, high][usize::from(pen & 1)],
        Mode::C64BitmapMulticolour => [bg[0], high, low, ram][usize::from(pen & 3)],
        Mode::Spectrum => {
            let bright = if ram & 0x40 != 0 { 8 } else { 0 };
            return [(ram >> 3) & 7, ram & 7][usize::from(pen & 1)] + bright;
        }
        Mode::Bits(..) => return pen,
    };
    c & 15
}

/// The pen a pixel's value is: the value itself, but for a hires character in multicolour text, whose set bits are
/// pen 11 (Character colour).
fn pen_of_value(mode: Mode, wide: bool, value: u8) -> u8 {
    if mode == Mode::C64Multicolour && !wide && value != 0 { 3 } else { value }
}

/// The value a pen paints into a character's pixel (or pair, for wide pixels), or None if the character can't
/// show it (Multicolour 1 and 2 in a hires character of multicolour text).
fn value_of_pen(mode: Mode, wide: bool, pen: u8) -> Option<u8> {
    match mode {
        Mode::C64Multicolour if !wide => match pen {
            0 => Some(0),
            3 => Some(1),
            _ => None,
        },
        Mode::Bits(bits, _) => (u16::from(pen) < 1u16 << bits).then_some(pen),
        _ if wide => (pen < 4).then_some(pen),
        _ => (pen < 2).then_some(pen),
    }
}

/// What a character becomes from the pens painted over it: each pixel (or pair) painted takes its pen's value;
/// one rubbed out, 0; one a character can't show, or not painted, stays as it was.
fn pen_values(p: &Project, tile: usize, char: usize, painted: &Painted) -> [u8; 64] {
    let wide = p.wide(p.colours_for(tile, char));
    let shape = shape_of(p, char);
    let mut values = p.chars.get(shape).map_or([0; 64], |c| c.pixels);
    let changed = |i: usize| painted.before[i] != painted.now[i];
    if wide {
        for u in 0..32 {
            let left = (u / 4) * CHAR + (u % 4) * 2;
            let Some(i) = [left, left + 1].into_iter().find(|&i| changed(i)) else { continue };
            let (pen, solid) = painted.now[i];
            let value = if solid { value_of_pen(p.mode, true, pen) } else { Some(0) };
            if let Some(v) = value {
                values[left] = (v >> 1) & 1;
                values[left + 1] = v & 1;
            }
        }
    } else {
        for (i, v) in values.iter_mut().enumerate() {
            if changed(i) {
                let (pen, solid) = painted.now[i];
                if let Some(value) = if solid { value_of_pen(p.mode, false, pen) } else { Some(0) } {
                    *v = value;
                }
            }
        }
    }
    values
}

/// The pixel values whose colour is a character's own to choose (rather than the machine's backgrounds).
fn free_pens(mode: Mode, wide: bool) -> &'static [u8] {
    match mode {
        Mode::C64Hires | Mode::C64Ecm => &[1],
        Mode::C64Multicolour if wide => &[3],
        Mode::C64Multicolour => &[1],
        Mode::C64BitmapHires | Mode::Spectrum => &[0, 1],
        Mode::C64BitmapMulticolour => &[1, 2, 3],
        Mode::Bits(..) => &[],
    }
}

/// Whether a pen of the character's own can be this colour: multicolour text's own colour is one of the first eight.
fn allowed(mode: Mode, index: u8) -> bool {
    match mode {
        Mode::C64Multicolour => index < 8,
        _ => true,
    }
}

/// Sets the colour a pixel value shows as, in the colours where it's kept.
fn set_pen(mode: Mode, colours: &mut Colours, value: u8, index: u8) {
    match (mode, value) {
        (Mode::C64Hires | Mode::C64Ecm, _) => colours[0] = index & 15,
        (Mode::C64Multicolour, _) => colours[0] = (colours[0] & 8) | (index & 7),
        (Mode::C64BitmapHires, 0) => colours[1] = index & 15,
        (Mode::C64BitmapHires, _) => colours[2] = index & 15,
        (Mode::C64BitmapMulticolour, 1) => colours[2] = index & 15,
        (Mode::C64BitmapMulticolour, 2) => colours[1] = index & 15,
        (Mode::C64BitmapMulticolour, _) => colours[0] = index & 15,
        (Mode::Spectrum, 0) => colours[0] = (colours[0] & !0x38) | ((index & 7) << 3),
        (Mode::Spectrum, _) => colours[0] = (colours[0] & !0x07) | (index & 7),
        (Mode::Bits(..), _) => {}
    }
}

/// One character's place on a layer as painted: each of its 64 pixels before the stroke and now, as (index, solid).
struct Painted {
    before: [(u8, bool); 64],
    now: [(u8, bool); 64],
}

/// What a character becomes from what was painted over it: its pixel values (the same for the places not painted)
/// and its colours, recoloured if `adjust` lets them be.
fn solve(p: &Project, palette: &Palette, tile: usize, char: usize, painted: &Painted, adjust: bool) -> ([u8; 64], Colours) {
    let mut colours = p.colours_for(tile, char);
    let wide = p.wide(colours);
    let shape = shape_of(p, char);
    let units = if wide { 32 } else { 64 };
    // A unit is a pixel, or a pair of them for wide pixels.
    let pixels_of = |u: usize| if wide { vec![(u / 4) * CHAR + (u % 4) * 2, (u / 4) * CHAR + (u % 4) * 2 + 1] } else { vec![u] };
    let changed = |i: usize| painted.before[i] != painted.now[i];
    let wanted: Vec<Option<Option<u8>>> = (0..units)
        .map(|u| {
            let px = pixels_of(u);
            let i = px.iter().copied().find(|&i| changed(i))?;
            let (index, solid) = painted.now[i];
            // Rubbed out: the background, as the tile map editor's right button.
            Some(solid.then_some(index))
        })
        .collect();
    let old = |u: usize| p.pixel(shape, (u * if wide { 2 } else { 1 }) % CHAR, pixels_of(u)[0] / CHAR, wide);
    let pens_now = |c: Colours| (0..if matches!(p.mode, Mode::Bits(..)) { 1u16 << p.mode.bits() } else if wide { 4 } else { 2 }).map(|v| pen_index(p, v as u8, c, char)).collect::<Vec<u8>>();
    // The Spectrum's two colours share BRIGHT: the colour painted most decides it.
    let mut spectrum_bright = colours[0] & 0x40 != 0;
    if adjust && p.mode == Mode::Spectrum {
        // Black is black either way, so it doesn't count.
        let mut counts = [0usize; 16];
        for w in wanted.iter().flatten().flatten() {
            if w & 7 != 0 {
                counts[usize::from(w & 15)] += 1;
            }
        }
        if let Some(top) = (0..16u8).filter(|&i| counts[usize::from(i)] > 0).max_by_key(|&i| counts[usize::from(i)]) {
            spectrum_bright = top >= 8;
        }
        colours[0] = (colours[0] & !0x40) | if spectrum_bright { 0x40 } else { 0 };
    }
    let norm = |i: u8| if adjust && p.mode == Mode::Spectrum { (i & 7) + if spectrum_bright { 8 } else { 0 } } else { i };
    let mut pens = pens_now(colours);
    if adjust {
        // How much each colour is wanted: those painted far more than those already there.
        let mut weight = [0usize; 256];
        for (u, want) in wanted.iter().enumerate() {
            match *want {
                Some(Some(i)) => weight[usize::from(norm(i))] += 1000,
                Some(None) => {}
                None => {
                    if let Some(&i) = pens.get(usize::from(old(u))) {
                        weight[usize::from(i)] += 1;
                    }
                }
            }
        }
        let free = free_pens(p.mode, wide);
        let mut wants: Vec<u8> = (0..=255u8).filter(|&i| weight[usize::from(i)] >= 1000 && !pens.contains(&i) && allowed(p.mode, i)).collect();
        wants.sort_by_key(|&i| std::cmp::Reverse(weight[usize::from(i)]));
        let mut taken: Vec<u8> = Vec::new();
        for want in wants {
            // The pen of the character's own least wanted gives way, if it's wanted less.
            let pen = free.iter().copied().filter(|v| !taken.contains(v)).min_by_key(|&v| weight[usize::from(pens[usize::from(v)])]);
            if let Some(v) = pen
                && weight[usize::from(pens[usize::from(v)])] < weight[usize::from(want)]
            {
                set_pen(p.mode, &mut colours, v, want);
                taken.push(v);
                pens = pens_now(colours);
            }
        }
    }
    let mut values = [0u8; 64];
    for (u, want) in wanted.iter().enumerate() {
        let value = match *want {
            None => old(u),
            Some(None) => 0,
            Some(Some(i)) => {
                let i = norm(i);
                match pens.iter().position(|&pen| pen == i) {
                    Some(v) => v as u8,
                    None => {
                        let near = palette.nearest_of(palette.get(i), &pens);
                        pens.iter().position(|&pen| pen == near).unwrap_or(0) as u8
                    }
                }
            }
        };
        if wide {
            let at = pixels_of(u)[0];
            values[at] = (value >> 1) & 1;
            values[at + 1] = value & 1;
        } else {
            values[u] = value;
        }
    }
    (values, colours)
}

/// How much memory a tile map takes, roughly, for undo's budget.
fn project_bytes(p: &Project) -> usize {
    p.chars.len() * 72 + p.tiles.iter().map(|t| t.cells.len() * 2 + 24 + t.name.len()).sum::<usize>() + p.layers.iter().map(|l| l.cells.len() * 2 + 32).sum::<usize>() + p.palette.len() * 3 + 256
}

impl Edit {
    pub(super) fn tile_bytes(before: &Project, after: &Project) -> usize {
        project_bytes(before) + project_bytes(after)
    }
}

/// The format of a page showing a tile map of this mode and size: the machine's fixed colours for the C64 and the
/// Spectrum, the tile map's own palette for the modes of so many bits.
pub fn tile_format(p: &Project) -> Format {
    let (w, h) = (p.map_size.0 * p.tile_size.0 * CHAR, p.map_size.1 * p.tile_size.1 * CHAR);
    let mut f = Format::custom(w, h, 16);
    f.id = "tile-map";
    f.group = "Tile map";
    f.name = "Tile map";
    f.size_fixed = true;
    f.max_size = (w, h);
    if p.mode.c64() {
        f.palette = crate::c64_gfx::PEPTO.to_vec();
        f.fixed = true;
        f.aspect = crate::c64_gfx::PIXEL_ASPECT;
    } else if p.mode == Mode::Spectrum {
        f.palette = crate::retro_convert::SPECTRUM.to_vec();
        f.fixed = true;
    } else {
        let n = 1usize << p.mode.bits();
        let mut colours = p.palette.clone();
        colours.resize(n, [0, 0, 0]);
        colours.truncate(n);
        f.palette = colours;
    }
    f
}

/// The colours every character shares, as the Tiles panel lists them: each one's place in `Project::backgrounds`
/// and its name.
pub fn shared_colour_slots(mode: Mode) -> &'static [(usize, &'static str)] {
    match mode {
        Mode::C64Multicolour => &[(0, "00 Background ($D021)"), (1, "01 Multicolour 1 ($D022)"), (2, "10 Multicolour 2 ($D023)")],
        Mode::C64Ecm => &[(0, "Background 0 ($D021)"), (1, "Background 1 ($D022)"), (2, "Background 2 ($D023)"), (3, "Background 3 ($D024)")],
        Mode::C64Hires => &[(0, "0 Background ($D021)")],
        Mode::C64BitmapMulticolour => &[(0, "00 Background ($D021)")],
        _ => &[],
    }
}

/// The colours a tile or character has of its own (or all have, when the colours are the same everywhere), as the
/// Tiles panel lists them: each one's place in `Colours` and its name. The Spectrum's is its attribute, shown as
/// ink, paper and bright (and flash).
pub fn own_colour_slots(mode: Mode) -> &'static [(usize, &'static str)] {
    match mode {
        Mode::C64BitmapHires => &[(2, "1 Ink (screen RAM high nibble)"), (1, "0 Paper (screen RAM low nibble)")],
        Mode::C64BitmapMulticolour => &[(2, "01 Screen RAM high nibble"), (1, "10 Screen RAM low nibble"), (0, "11 Colour RAM")],
        Mode::C64Multicolour => &[(0, "11 Character colour (colour RAM)")],
        Mode::C64Hires => &[(0, "1 Character colour (colour RAM)")],
        Mode::C64Ecm => &[(0, "1 Foreground (colour RAM)")],
        Mode::Spectrum => &[(0, "Attribute")],
        Mode::Bits(..) => &[],
    }
}

/// One plain line on how the mode's hardware keeps colours, for under the Colours section.
pub fn hardware_note(mode: Mode) -> &'static str {
    match mode {
        Mode::C64Multicolour => "In multicolour text, Background and Multicolour 1 and 2 are shared by the whole screen; each character has one colour of its own, 0\u{2013}7 (Character colour, in colour RAM), and its Multicolour switch says whether it shows all four pens or is hires",
        Mode::C64Hires => "In hires text, the background is shared by the whole screen; each character has one colour of its own (Character colour, in colour RAM)",
        Mode::C64Ecm => "In extended background colour text, the four backgrounds are shared; the top two bits of a character's number choose its background, and each character has one colour of its own (in colour RAM)",
        Mode::C64BitmapHires => "In hires bitmap, each 8\u{D7}8 cell has its own Ink and Paper (the screen RAM's two nibbles)",
        Mode::C64BitmapMulticolour => "In multicolour bitmap, the background is shared; each cell has three colours of its own (the screen RAM's two nibbles and colour RAM)",
        Mode::Spectrum => "On the Spectrum, each 8\u{D7}8 cell has its own INK (set bits) and PAPER (clear bits), BRIGHT for both, and FLASH; nothing is shared",
        Mode::Bits(..) => "",
    }
}

/// The most pixels (all layers together) a tile map's page may have for a stroke to be shown read into the tile map
/// as it's painted: drawing every layer again as the mouse moves is quick enough up to this.
const PREVIEW_PIXELS: usize = 1 << 19;

/// The most pixels a tile map's page may have, all its layers together.
pub const MOST_PIXELS: usize = 1 << 27;

impl Page {
    /// A page showing a tile map to paint, a layer for each map layer, painted with the mode's pens.
    pub fn from_tile_map(project: Project) -> Page {
        Page::tile_page(project, true)
    }

    /// A page showing a tile map in colours, read back by the colour rules: for a picture made into tiles, and for
    /// saving the map as a picture.
    pub fn from_tile_map_colours(project: Project) -> Page {
        Page::tile_page(project, false)
    }

    /// The map as a picture of its colours (a page that isn't a tile map's), to save as one.
    pub fn tile_picture(&self) -> Option<Page> {
        let project = self.tile_project()?;
        let mut page = Page::from_tile_map_colours(project);
        page.tiles = None;
        for (to, from) in page.layers.iter_mut().zip(&self.layers) {
            to.props = from.props.clone();
        }
        Some(page)
    }

    fn tile_page(project: Project, pens: bool) -> Page {
        let mut page = Page::new(tile_format(&project));
        let (w, h) = (page.width, page.height);
        page.layers = project
            .layers
            .iter()
            .enumerate()
            .map(|(n, l)| {
                let mut layer = Layer::transparent(w, h, true, &layer_name(&l.name, n));
                layer.props.visible = l.shown;
                layer
            })
            .collect();
        let mut tm = TileMap::new(project);
        tm.pens &= pens;
        page.tiles = Some(Box::new(tm));
        page.show_pens(None);
        page.render_tiles();
        page
    }

    /// On a page painted with pens: the palette made the pens, in the colours they have in the character at a page
    /// pixel (on the current layer), or in the chosen tile's chosen character when there's none. Says whether they
    /// changed.
    pub fn show_pens(&mut self, at: Option<(i32, i32)>) -> bool {
        let layer = self.current;
        let Some(tm) = self.tiles.as_deref() else { return false };
        if !tm.pens {
            return false;
        }
        let (t, c) = at.and_then(|(x, y)| tm.under(layer, x, y)).map_or((tm.tile, tm.char), |(_, t, c)| (t, c));
        let colours = tm.pen_colours(t, c);
        if self.palette.colours == colours && self.palette.len() == colours.len() {
            return false;
        }
        self.palette = Palette::fixed(colours);
        true
    }

    /// On a page painted with pens, each pixel of a rectangle of what's seen shown in the colour its pen has in
    /// its own character (that of the highest layer showing there).
    pub(crate) fn show_pen_colours(&self, flat: &mut super::flatten::Flat, rect: Rect) {
        let Some(tm) = self.tiles.as_deref() else { return };
        if !tm.pens || flat.index.is_empty() {
            return;
        }
        let r = rect.intersect(self.rect());
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let at = y as usize * self.width + x as usize;
                if flat.alpha[at] == 0 {
                    continue;
                }
                let Some(n) = (0..self.layers.len()).rev().find(|&n| self.layers[n].props.visible && self.layers[n].alpha_at(x, y) > 0) else { continue };
                let Some(Ink::Index(pen)) = self.layers[n].ink_at(x, y) else { continue };
                if let Some(c) = tm.pen_colour_at(n, x, y, pen).and_then(|c| tm.machine.get(usize::from(c))) {
                    flat.rgb[at] = *c;
                }
            }
        }
    }

    /// The tile map this page shows, if it shows one.
    pub fn tile_map(&self) -> Option<&TileMap> {
        self.tiles.as_deref()
    }

    /// The Tiles panel's choices. Changes to the tile map itself go through `change_tiles`, to be undone.
    pub fn tile_map_mut(&mut self) -> Option<&mut TileMap> {
        self.tiles.as_deref_mut()
    }

    /// The tile map as it's saved: with the layers' names and whether they're shown as the Layers panel has them.
    pub fn tile_project(&self) -> Option<Project> {
        let mut p = self.tiles.as_ref()?.project.clone();
        for (n, (map, layer)) in p.layers.iter_mut().zip(&self.layers).enumerate() {
            map.shown = layer.props.visible;
            if layer.props.name != layer_name(&map.name, n) {
                map.name = layer.props.name.clone();
            }
        }
        Some(p)
    }

    /// Every layer drawn again from the tile map.
    fn render_tiles(&mut self) {
        let Page { tiles, layers, .. } = self;
        let Some(tm) = tiles.as_deref() else { return };
        let p = &tm.project;
        let (tw, th) = tm.tile_pixels();
        let (mw, mh) = p.map_size;
        let width = mw * tw;
        let mut drawn: Vec<Option<Vec<u8>>> = vec![None; p.tiles.len()];
        let blank = vec![0u8; tw * th];
        for (n, map) in p.layers.iter().enumerate() {
            let Some(layer) = layers.get_mut(n) else { break };
            if layer.width != width || layer.height != mh * th {
                continue;
            }
            let Layer { surface: Surface::Indexed(v), mask, .. } = layer else { continue };
            for my in 0..mh {
                for mx in 0..mw {
                    let t = usize::from(map.cells[my * mw + mx]);
                    let solid = if n > 0 && t == 0 { 0 } else { 255 };
                    let pixels: &[u8] = match drawn.get_mut(t) {
                        Some(slot) => slot.get_or_insert_with(|| tile_indexes(p, t, tm.pens)),
                        None => &blank,
                    };
                    for y in 0..th {
                        let at = (my * th + y) * width + mx * tw;
                        v[at..at + tw].copy_from_slice(&pixels[y * tw..(y + 1) * tw]);
                        mask[at..at + tw].fill(solid);
                    }
                }
            }
        }
    }

    /// Puts a tile map in place (undoing or redoing) and draws the layers from it.
    pub(super) fn put_tile_project(&mut self, project: &Project) {
        let Some(tm) = self.tiles.as_deref_mut() else { return };
        tm.project = project.clone();
        tm.fit();
        if matches!(project.mode, Mode::Bits(..)) {
            let mut colours = project.palette.clone();
            colours.resize(self.palette.len(), [0, 0, 0]);
            self.palette.colours = colours;
        }
        self.render_tiles();
    }

    /// While a stroke is open on a tile map's page: what it has painted so far read into the tile map, and the
    /// layers drawn again from that, so that what the colour rules make of it (a character's colours changed, its
    /// other pixels shown in them, every place it's used) shows as it's painted, not only when the stroke ends. The
    /// tile map as the stroke found it is kept, and each time it starts again from that, so the stroke ends as one
    /// step from where it began. Says whether anything was drawn again. Only for pages small enough to draw again
    /// as the mouse moves (a tile on its own always is).
    pub fn tile_preview(&mut self) -> bool {
        let Some(stroke) = self.stroke.take() else { return false };
        let small = self.width * self.height * self.layers.len() <= PREVIEW_PIXELS;
        let shown = match self.tiles.as_deref_mut() {
            Some(tm) if small && stroke.grey.is_none() && !stroke.dirty.is_empty() => {
                let from = tm.stroke_from.get_or_insert_with(|| Box::new(tm.project.clone()));
                tm.project = (**from).clone();
                true
            }
            _ => false,
        };
        if shown {
            self.read_back(stroke.layer, &stroke.before, stroke.dirty);
            self.render_tiles();
        }
        self.stroke = Some(stroke);
        shown
    }

    /// Whether a stroke is open (being painted).
    pub fn stroke_open(&self) -> bool {
        self.stroke.is_some()
    }

    /// A tile map shown for now, while a stroke elsewhere (on a tile open on its own) is painted, without a step:
    /// `tile_stroke_gone` puts back the tile map as it was before, for the step to be made from that.
    pub fn show_tiles_for_now(&mut self, project: Project) {
        let Some(tm) = self.tiles.as_deref_mut() else { return };
        if tm.stroke_from.is_none() {
            tm.stroke_from = Some(Box::new(tm.project.clone()));
        }
        tm.project = project;
        self.render_tiles();
    }

    /// The stroke given up (or forgotten for an undo, or painted elsewhere and ended): the tile map as it was
    /// before, if it was being shown with the stroke read into it.
    pub fn tile_stroke_gone(&mut self) {
        let Some(from) = self.tiles.as_deref_mut().and_then(|tm| tm.stroke_from.take()) else { return };
        if let Some(tm) = self.tiles.as_deref_mut() {
            tm.project = *from;
        }
        self.render_tiles();
    }

    /// What a stroke painted on a tile map's layer, read back into the tile map as one step.
    pub(super) fn end_tile_stroke(&mut self, stroke: Stroke) -> Option<Rect> {
        // Read again from the tile map as the stroke found it, if it was shown read in as it went.
        if let Some(tm) = self.tiles.as_deref_mut()
            && let Some(from) = tm.stroke_from.take()
        {
            tm.project = *from;
        }
        if stroke.dirty.is_empty() {
            self.render_tiles();
            return None;
        }
        let before = self.tiles.as_ref()?.project.clone();
        self.read_back(stroke.layer, &stroke.before, stroke.dirty);
        self.render_tiles();
        let after = self.tiles.as_ref()?.project.clone();
        if after != before {
            self.history.push(Step { name: stroke.name, edits: vec![Edit::Tiles { before: Box::new(before), after: Box::new(after) }], current: (stroke.layer, stroke.layer) });
        }
        Some(self.rect())
    }

    /// The tile map's side of `commit`: what changes the layers' pixels (Clear, the effects) is read back into the
    /// tile map; what would change the layers themselves (adding, taking out, moving, merging, a new size, a mask, a
    /// layer moved off its place) is refused, as the layers are the map's. Layer names, eyes and the palette change
    /// as on any picture.
    pub(super) fn tile_commit(&mut self, name: &str, edits: Vec<Edit>, current: usize) {
        let refused = edits.iter().any(|e| match e {
            Edit::Insert { .. } | Edit::Remove { .. } | Edit::Move { .. } | Edit::Whole { .. } | Edit::HamRows { .. } | Edit::HamMode { .. } | Edit::Grey { .. } => true,
            Edit::Props { after, .. } => after.offset != (0, 0),
            _ => false,
        });
        if refused {
            return;
        }
        let Some(before) = self.tiles.as_ref().map(|t| t.project.clone()) else { return };
        let was = self.current;
        let mut kept = Vec::new();
        for e in edits {
            self.apply(&e, true);
            match e {
                Edit::Pixels { layer, before, .. } => {
                    let rect = before.rect;
                    self.read_back(layer, &before, rect);
                }
                Edit::Palette { .. } => {
                    let colours = self.palette.colours.clone();
                    if let Some(tm) = self.tiles.as_deref_mut()
                        && matches!(tm.project.mode, Mode::Bits(..))
                    {
                        tm.project.palette = colours;
                    }
                    kept.push(e);
                }
                other => kept.push(other),
            }
        }
        self.render_tiles();
        let after = self.tiles.as_ref().map(|t| t.project.clone()).unwrap_or_else(|| before.clone());
        if after != before {
            kept.push(Edit::Tiles { before: Box::new(before), after: Box::new(after) });
        }
        self.current = current.min(self.layers.len() - 1);
        if !kept.is_empty() {
            self.history.push(Step { name: name.to_string(), edits: kept, current: (was, self.current) });
        }
    }

    /// A change to the tile map made by `f` (the Tiles panel's operations, the map tools), as one step named
    /// `name`. Says whether anything changed.
    pub fn change_tiles(&mut self, name: &str, f: impl FnOnce(&mut TileMap)) -> bool {
        self.cancel_stroke();
        let Some(tm) = self.tiles.as_deref_mut() else { return false };
        let before = tm.project.clone();
        f(tm);
        tm.fit();
        if tm.project == before {
            return false;
        }
        let after = tm.project.clone();
        self.render_tiles();
        let current = self.current;
        self.history.push(Step { name: name.to_string(), edits: vec![Edit::Tiles { before: Box::new(before), after: Box::new(after) }], current: (current, current) });
        true
    }

    /// The map layer the map tools work on: the current layer.
    fn map_layer(&self) -> usize {
        let layers = self.tiles.as_ref().map_or(1, |t| t.project.layers.len());
        self.current.min(layers.saturating_sub(1))
    }

    /// A press of the map tool in hand at a page pixel; `right` is the right button, which takes up the tile there.
    /// Says whether there was a map tool to use.
    pub fn map_press(&mut self, x: i32, y: i32, right: bool) -> bool {
        let layer = self.map_layer();
        let Some(tm) = self.tiles.as_deref_mut() else { return false };
        let Some(tool) = tm.tool else { return false };
        let Some((mx, my)) = tm.place_at(x, y) else { return true };
        if right {
            let t = tm.project.get(layer, mx, my);
            tm.choose(usize::from(t));
            return true;
        }
        match tool {
            MapTool::Place => {
                tm.drag = Some(Box::new(tm.project.clone()));
                self.map_drag(x, y);
            }
            MapTool::Fill => {
                let brush = tm.brush.clone();
                self.change_tiles("Fill with a tile", |tm| tm.project.fill(layer, mx, my, &brush));
            }
            MapTool::Pick => {
                // The tile, and the character of it clicked.
                if let Some((_, t, c)) = tm.under(layer, x, y) {
                    tm.choose(t);
                    tm.char = c;
                }
            }
            MapTool::Select => {
                tm.select_from = Some((mx, my));
                tm.selection = Some((mx, my, 1, 1));
            }
        }
        true
    }

    /// The mouse moved with a map tool's button down.
    pub fn map_drag(&mut self, x: i32, y: i32) {
        let layer = self.map_layer();
        let Some(tm) = self.tiles.as_deref_mut() else { return };
        let (mw, mh) = tm.project.map_size;
        let clamp = |v: i32, most: usize| (v.max(0) as usize).min(most.saturating_sub(1));
        let (tw, th) = tm.tile_pixels();
        match tm.tool {
            Some(MapTool::Place) if tm.drag.is_some() => {
                let Some((mx, my)) = tm.place_at(x, y) else { return };
                let brush = tm.brush.clone();
                let was = tm.project.copy(layer, (mx, my, brush.width, brush.height));
                tm.project.stamp(layer, mx, my, &brush);
                if tm.project.copy(layer, (mx, my, brush.width, brush.height)) != was {
                    self.render_tiles();
                }
            }
            Some(MapTool::Select) => {
                if let Some((ax, ay)) = tm.select_from {
                    let (bx, by) = (clamp(x.div_euclid(tw as i32), mw), clamp(y.div_euclid(th as i32), mh));
                    tm.selection = Some((ax.min(bx), ay.min(by), ax.abs_diff(bx) + 1, ay.abs_diff(by) + 1));
                }
            }
            _ => {}
        }
    }

    /// The map tool's button let go: a drag of the Place tool becomes one step.
    pub fn map_release(&mut self) {
        let Some(tm) = self.tiles.as_deref_mut() else { return };
        tm.select_from = None;
        let Some(before) = tm.drag.take() else { return };
        if tm.project != *before {
            let after = Box::new(tm.project.clone());
            let current = self.current;
            self.history.push(Step { name: "Place tiles".to_string(), edits: vec![Edit::Tiles { before, after }], current: (current, current) });
        }
    }

    /// A new tile made from the chosen one (see `TileMap::new_tile`), as one step.
    pub fn new_tile(&mut self) -> Result<usize, String> {
        let mut made = Err(String::new());
        self.change_tiles("New tile", |tm| made = tm.new_tile());
        made
    }

    /// The block selected on the map copied, to place.
    pub fn copy_map_block(&mut self) -> bool {
        let layer = self.map_layer();
        let Some(tm) = self.tiles.as_deref_mut() else { return false };
        let Some(area) = tm.selection else { return false };
        tm.brush = tm.project.copy(layer, area);
        tm.tool = Some(MapTool::Place);
        true
    }

    /// The block selected on the map set to tile 0, as one step.
    pub fn clear_map_block(&mut self) -> bool {
        let layer = self.map_layer();
        let Some(area) = self.tiles.as_ref().and_then(|t| t.selection) else { return false };
        self.change_tiles("Clear tiles", |tm| tm.project.clear(layer, area))
    }

    /// What was painted on a layer, in `rect` (the layer's places), read into the tile map. `before` holds the
    /// layer's pixels before, at least over `rect`.
    fn read_back(&mut self, layer: usize, before: &Block, rect: Rect) {
        let Page { tiles, layers, palette, .. } = self;
        let Some(tm) = tiles.as_deref_mut() else { return };
        let Some(now) = layers.get(layer) else { return };
        if layer >= tm.project.layers.len() {
            return;
        }
        let rect = rect.intersect(now.full()).intersect(before.rect);
        if rect.is_empty() {
            return;
        }
        let at_before = |x: i32, y: i32| {
            let i = (y - before.rect.y0) as usize * before.rect.width() as usize + (x - before.rect.x0) as usize;
            let index = match &before.surface {
                Surface::Indexed(v) => v[i],
                Surface::Rgb(_) => 0,
            };
            (index, before.mask[i] != 0)
        };
        let at_now = |x: i32, y: i32| {
            let i = y as usize * now.width + x as usize;
            let index = match &now.surface {
                Surface::Indexed(v) => v[i],
                Surface::Rgb(_) => 0,
            };
            (index, now.mask[i] != 0)
        };
        let c = CHAR as i32;
        // The characters' places painted, each with what was there and what is now.
        let mut painted: Vec<((usize, usize), Painted)> = Vec::new();
        for gy in rect.y0 / c..=(rect.y1 - 1) / c {
            for gx in rect.x0 / c..=(rect.x1 - 1) / c {
                let mut cell = Painted { before: [(0, false); 64], now: [(0, false); 64] };
                let mut any = false;
                for i in 0..64 {
                    let (x, y) = (gx * c + (i % CHAR) as i32, gy * c + (i / CHAR) as i32);
                    // Only what's in the rectangle can have changed (and only it is in `before`).
                    let now_px = at_now(x, y);
                    let was = if rect.contains(x, y) { at_before(x, y) } else { now_px };
                    cell.before[i] = was;
                    cell.now[i] = now_px;
                    any |= was != now_px;
                }
                if any {
                    painted.push(((gx as usize, gy as usize), cell));
                }
            }
        }
        if painted.is_empty() {
            return;
        }
        let pens = tm.pens;
        let p = &mut tm.project;
        let (tw, th) = p.tile_size;
        let place = |(gx, gy): (usize, usize)| ((gx / tw, gy / th), (gy % th) * tw + gx % tw);
        // The places painted given their own tile and characters first, where they must have them: always on the
        // layers above the first where tile 0 (which shows nothing there) is painted, and everywhere with shared
        // tiles not changed everywhere.
        let mut tile_uses = vec![0usize; p.tiles.len()];
        for l in &p.layers {
            for &t in &l.cells {
                if let Some(u) = tile_uses.get_mut(usize::from(t)) {
                    *u += 1;
                }
            }
        }
        let mut char_uses = vec![0usize; p.chars.len()];
        for t in &p.tiles {
            for &ch in &t.cells {
                if let Some(u) = char_uses.get_mut(usize::from(ch)) {
                    *u += 1;
                }
            }
        }
        let mut seen: Vec<(usize, usize)> = Vec::new();
        for (g, _) in &painted {
            let ((mx, my), _) = place(*g);
            if seen.contains(&(mx, my)) {
                continue;
            }
            seen.push((mx, my));
            let t = usize::from(p.get(layer, mx, my));
            let see_through = layer > 0 && t == 0;
            if tm.shared && !see_through {
                continue;
            }
            let mut own = t;
            if (see_through || tile_uses.get(t).copied().unwrap_or(0) > 1) && p.tiles.len() < 65536 && t < p.tiles.len() {
                let copy = p.tiles[t].clone();
                for &ch in &copy.cells {
                    if let Some(u) = char_uses.get_mut(usize::from(ch)) {
                        *u += 1;
                    }
                }
                p.tiles.push(copy);
                tile_uses[t] -= 1;
                tile_uses.push(1);
                own = p.tiles.len() - 1;
                p.set(layer, mx, my, own as u16);
            }
            // ECM's shapes are the first 64 characters' only: there are no more to give.
            if p.mode == Mode::C64Ecm || own >= p.tiles.len() {
                continue;
            }
            for (g2, _) in &painted {
                let ((x2, y2), k) = place(*g2);
                if (x2, y2) != (mx, my) {
                    continue;
                }
                let ch = p.tile_char(own, k);
                if char_uses.get(ch).copied().unwrap_or(0) > 1 && p.chars.len() < 65536 {
                    char_uses[ch] -= 1;
                    p.chars.push(p.chars[ch].clone());
                    char_uses.push(1);
                    p.tiles[own].cells[k] = (p.chars.len() - 1) as u16;
                }
            }
        }
        // Then each character painted takes what was painted on it, in turn, so that a character painted in two
        // places keeps both.
        for (g, cell) in &painted {
            let ((mx, my), k) = place(*g);
            let t = usize::from(p.get(layer, mx, my));
            let ch = p.tile_char(t, k);
            if ch >= p.chars.len() {
                continue;
            }
            let shape = shape_of(p, ch);
            if pens {
                // Pens are the values: nothing to match, no colours to change.
                p.chars[shape].pixels = pen_values(p, t, ch, cell);
                continue;
            }
            let adjust = p.colouring != Colouring::Project && !matches!(p.mode, Mode::Bits(..));
            let (values, colours) = solve(p, palette, t, ch, cell, adjust);
            p.chars[shape].pixels = values;
            match p.colouring {
                Colouring::Project => {}
                Colouring::Tile => {
                    if let Some(tile) = p.tiles.get_mut(t) {
                        tile.colours = colours;
                    }
                }
                Colouring::Char => p.chars[ch].colours = colours,
            }
        }
    }
}

/// A map layer's name in the Layers panel: its own, or "Layer n" when it has none.
fn layer_name(name: &str, n: usize) -> String {
    if name.is_empty() { crate::i18n::tf!("Layer {}", n + 1) } else { name.to_string() }
}

/// A tile's pixels as the page keeps them, across then down: pens, or palette indexes of the machine's colours.
fn tile_indexes(p: &Project, tile: usize, pens: bool) -> Vec<u8> {
    let (tw, th) = p.tile_size;
    let width = tw * CHAR;
    let mut out = vec![0u8; width * th * CHAR];
    let Some(t) = p.tiles.get(tile) else { return out };
    for (cell, &char) in t.cells.iter().enumerate().take(tw * th) {
        let char = usize::from(char);
        let colours = p.colours_for(tile, char);
        let wide = p.wide(colours);
        let shape = shape_of(p, char);
        let Some(c) = p.chars.get(shape) else { continue };
        let (cx, cy) = ((cell % tw) * CHAR, (cell / tw) * CHAR);
        for i in 0..64 {
            let value = if wide {
                let left = i & !1;
                (c.pixels[left] << 1) | c.pixels[left + 1]
            } else {
                c.pixels[i]
            };
            out[(cy + i / CHAR) * width + cx + i % CHAR] = if pens { pen_of_value(p.mode, wide, value) } else { pen_index(p, value, colours, char) };
        }
    }
    out
}

#[cfg(test)]
#[path = "tiles_tests.rs"]
mod tests;

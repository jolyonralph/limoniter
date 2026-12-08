//! LimAmp skins in Limonite Paint, the part with no screen: a skin as a project of thirteen sheet pictures and two
//! colour files, made from LimAmp's own skin, the skin in use or a `.wsz`; the table of every sprite (what each part
//! of each sheet is called and where it is); LimAmp's three windows drawn from the sheets for the live preview; and
//! the `.wsz` writer (BMPs of 24 bits, or 8 bits with a palette where the original was 8-bit and the sheet has 256
//! colours or fewer, `pledit.txt`, `viscolor.txt`, a `readme.txt`, and the files Paint doesn't know kept as they were).

use super::page::{Layer, Page, Surface};
use crate::i18n::{tf, tr};
use crate::limamp_skin::{self as skin, Image, PlColours, Rgb, Sheet, Skin, Sprite};
use std::collections::{HashMap, HashSet};

/// A skin being edited.
#[derive(Clone, Debug)]
pub struct SkinProject {
    pub name: String,
    pub maker: String,
    /// The pictures as they were last put back from Paint (the sheet in hand is in Paint's page).
    pub images: HashMap<Sheet, Image>,
    /// The sheets that were 8-bit bitmaps in the file they came from (saved 8-bit again when they still fit).
    pub eight: HashSet<Sheet>,
    /// The sheets that came from a file (the rest are LimAmp's own, drawn in code, until painted).
    pub from_file: Vec<Sheet>,
    pub pl: PlColours,
    pub font: String,
    pub vis: [Rgb; 24],
    /// Files of the archive that Paint doesn't edit (cursors, region.txt), kept as they were.
    pub extras: Vec<(String, Vec<u8>)>,
}

/// The names of the files Paint writes itself.
fn own_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    Sheet::ALL.iter().any(|s| s.file() == n) || ["pledit.txt", "viscolor.txt", "readme.txt", "nums_ex.bmp"].contains(&n.as_str())
}

impl SkinProject {
    /// The skin as LimAmp draws it (for the preview, and to try in LimAmp).
    pub fn to_skin(&self) -> Skin {
        Skin { name: self.name.clone(), sheets: self.images.clone(), vis: self.vis, pl: self.pl, from_skin: self.from_file.clone() }
    }

    /// A project from a skin LimAmp has (its own, or the one in use).
    pub fn from_skin(s: &Skin) -> SkinProject {
        // Sheets are opaque pictures: what the code left undrawn is black, as it is in a bitmap.
        let images = s.sheets.iter().map(|(k, i)| (*k, Image { w: i.w, h: i.h, px: i.px.iter().map(|p| [p[0], p[1], p[2], 255]).collect() })).collect();
        SkinProject { name: s.name.clone(), maker: String::new(), images, eight: HashSet::new(), from_file: s.from_skin.clone(), pl: s.pl, font: "Arial".into(), vis: s.vis, extras: Vec::new() }
    }

    /// A new skin: LimAmp's own, each sheet as the code draws it.
    pub fn new_own() -> SkinProject {
        let mut p = SkinProject::from_skin(&Skin::own());
        p.name = tr("My skin").to_string();
        p.from_file.clear();
        p
    }

    /// A project from a `.wsz`: the sheets it has (a missing one is LimAmp's own), the colour files, the bit depths,
    /// the font of the playlist, and every file it has besides.
    pub fn from_wsz(bytes: Vec<u8>, name: &str) -> Result<SkinProject, String> {
        let loaded = Skin::from_wsz(bytes.clone(), name)?;
        let mut p = SkinProject::from_skin(&loaded);
        let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes))?;
        let names = zip.file_names();
        let base = |n: &str| n.rsplit(['/', '\\']).next().unwrap_or(n).to_string();
        for sheet in Sheet::ALL {
            let found = names.iter().find(|n| base(n).eq_ignore_ascii_case(sheet.file()) || (sheet == Sheet::Numbers && base(n).eq_ignore_ascii_case("nums_ex.bmp") && !names.iter().any(|m| base(m).eq_ignore_ascii_case("numbers.bmp"))));
            if let Some(Ok(data)) = found.and_then(|n| zip.read_path(n))
                && data.len() > 30
                && u16::from_le_bytes([data[28], data[29]]) == 8
            {
                p.eight.insert(sheet);
            }
        }
        if let Some(Ok(data)) = names.iter().find(|n| base(n).eq_ignore_ascii_case("pledit.txt")).and_then(|n| zip.read_path(n)) {
            for line in String::from_utf8_lossy(&data).lines() {
                if let Some((k, v)) = line.split_once('=')
                    && k.trim().eq_ignore_ascii_case("font")
                    && !v.trim().is_empty()
                {
                    p.font = v.trim().to_string();
                }
            }
        }
        // The maker, as far as a readme says it ("Author: ..." or "By ...").
        if let Some(Ok(data)) = names.iter().find(|n| base(n).eq_ignore_ascii_case("readme.txt")).and_then(|n| zip.read_path(n)) {
            for line in String::from_utf8_lossy(&data).lines() {
                let lower = line.to_ascii_lowercase();
                for key in ["maker:", "author:", "by:", "made by"] {
                    if let Some(at) = lower.find(key) {
                        let who = line[at + key.len()..].trim().trim_start_matches([':', ' ']).to_string();
                        if p.maker.is_empty() && !who.is_empty() {
                            p.maker = who;
                        }
                    }
                }
            }
        }
        for n in names {
            let b = base(&n);
            if !own_file(&b)
                && let Some(Ok(data)) = zip.read_path(&n)
            {
                p.extras.push((b, data));
            }
        }
        Ok(p)
    }

    /// The `pledit.txt` the skin makes.
    pub fn pledit_txt(&self) -> String {
        let hex = |c: Rgb| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        format!("[Text]\r\nNormal={}\r\nCurrent={}\r\nNormalBG={}\r\nSelectedBG={}\r\nFont={}\r\n", hex(self.pl.normal), hex(self.pl.current), hex(self.pl.normal_bg), hex(self.pl.selected_bg), self.font)
    }

    /// The `viscolor.txt` the skin makes: the 24 colours, one a line.
    pub fn viscolor_txt(&self) -> String {
        self.vis.iter().enumerate().map(|(i, c)| format!("{},{},{}, // {i}\r\n", c[0], c[1], c[2])).collect()
    }

    /// The `readme.txt`: the skin's name and its maker.
    pub fn readme_txt(&self) -> String {
        let (name, maker) = (self.name.trim(), self.maker.trim());
        let mut out = format!("{name}\r\n");
        if !maker.is_empty() {
            out.push_str(&format!("Maker: {maker}\r\n"));
        }
        out.push_str("\r\nA skin for LimAmp, the music player in Limoniter, made in Limonite Paint.\r\n");
        out
    }

    /// The skin as a `.wsz`.
    pub fn wsz_bytes(&self) -> Vec<u8> {
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for sheet in Sheet::ALL {
            if let Some(image) = self.images.get(&sheet) {
                files.push((sheet.file().to_string(), bmp_bytes(image, self.eight.contains(&sheet))));
            }
        }
        files.push(("pledit.txt".into(), self.pledit_txt().into_bytes()));
        files.push(("viscolor.txt".into(), self.viscolor_txt().into_bytes()));
        files.push(("readme.txt".into(), self.readme_txt().into_bytes()));
        for (n, d) in &self.extras {
            files.push((n.clone(), d.clone()));
        }
        crate::geo_shp::zip_write(&files)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sheets and pages

/// A sheet as a true colour picture of one solid layer, ready to paint at its real size.
pub fn page_of(image: &Image) -> Page {
    let mut format = super::format::Format::custom(image.w, image.h, 256);
    format.kind = super::format::Kind::TrueColour;
    format.width = image.w;
    format.height = image.h;
    let mut page = Page::new(format);
    let mut layer = Layer::transparent(image.w, image.h, false, tr("Sheet"));
    layer.surface = Surface::Rgb(image.px.iter().map(|p| [p[0], p[1], p[2]]).collect());
    layer.mask = vec![255; image.w * image.h];
    page.layers = vec![layer];
    page.current = 0;
    page
}

/// What a page shows, as a sheet picture.
pub fn image_of(page: &Page) -> Image {
    let flat = page.flatten();
    Image { w: flat.width, h: flat.height, px: flat.rgb.iter().map(|c| [c[0], c[1], c[2], 255]).collect() }
}

// ---------------------------------------------------------------------------------------------------------------
// BMP

/// A bitmap of the picture: 8 bits with a palette when asked for and the picture has 256 colours or fewer, else 24.
pub fn bmp_bytes(image: &Image, want_eight: bool) -> Vec<u8> {
    let mut palette: Vec<Rgb> = Vec::new();
    let mut at: HashMap<Rgb, u8> = HashMap::new();
    let mut fits = want_eight;
    if want_eight {
        'all: for p in &image.px {
            let c = [p[0], p[1], p[2]];
            if let std::collections::hash_map::Entry::Vacant(slot) = at.entry(c) {
                if palette.len() == 256 {
                    fits = false;
                    break 'all;
                }
                slot.insert(palette.len() as u8);
                palette.push(c);
            }
        }
    }
    let (bits, colours) = if fits { (8usize, palette.len().max(1)) } else { (24, 0) };
    let stride = (image.w * bits).div_ceil(32) * 4;
    let head = 54 + colours * 4;
    let size = head + stride * image.h;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(head as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(image.w as u32).to_le_bytes());
    out.extend_from_slice(&(image.h as u32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(bits as u16).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&((stride * image.h) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&(colours as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    if fits {
        for i in 0..colours {
            let c = palette.get(i).copied().unwrap_or([0; 3]);
            out.extend_from_slice(&[c[2], c[1], c[0], 0]);
        }
    }
    for y in (0..image.h).rev() {
        let start = out.len();
        for x in 0..image.w {
            let p = image.px[y * image.w + x];
            if fits {
                out.push(at[&[p[0], p[1], p[2]]]);
            } else {
                out.extend_from_slice(&[p[2], p[1], p[0]]);
            }
        }
        while (out.len() - start) % 4 != 0 {
            out.push(0);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The sprites

/// A sprite with its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub label: String,
    pub sprite: Sprite,
}

fn pair(out: &mut Vec<Named>, base: &'static str, released: Sprite, pressed: Sprite) {
    let b = tr(base);
    out.push(Named { label: b.to_string(), sprite: released });
    out.push(Named { label: tf!("{b}, pressed"), sprite: pressed });
}

fn one(out: &mut Vec<Named>, base: &'static str, sprite: Sprite) {
    out.push(Named { label: tr(base).to_string(), sprite });
}

/// Every sprite of every sheet, named.
pub fn all_sprites() -> Vec<Named> {
    use skin::*;
    let mut o = Vec::new();
    one(&mut o, "Main window", MAIN_BG);
    one(&mut o, "Title bar, focused", TITLE_ON);
    one(&mut o, "Title bar, not focused", TITLE_OFF);
    one(&mut o, "Title bar, shaded, focused", SHADE_ON);
    one(&mut o, "Title bar, shaded, not focused", SHADE_OFF);
    pair(&mut o, "Menu button", BTN_MENU, pressed(BTN_MENU));
    pair(&mut o, "Minimise button", BTN_MINIMISE, pressed(BTN_MINIMISE));
    pair(&mut o, "Shade button", BTN_SHADE, pressed(BTN_SHADE));
    pair(&mut o, "Close button", BTN_CLOSE, pressed(BTN_CLOSE));
    for (i, name) in ["Previous", "Play", "Pause", "Stop", "Next"].into_iter().enumerate() {
        pair(&mut o, name, cbutton(i as u16, false), cbutton(i as u16, true));
    }
    pair(&mut o, "Eject", eject(false), eject(true));
    for n in 0..10u16 {
        o.push(Named { label: tf!("Digit {n}"), sprite: digit(n) });
    }
    one(&mut o, "Minus sign", MINUS);
    one(&mut o, "No minus sign", NO_MINUS);
    one(&mut o, "Small letters and figures", sp(Sheet::Text, 0, 0, 155, 18));
    one(&mut o, "Position bar", POS_BG);
    pair(&mut o, "Position thumb", POS_THUMB, POS_THUMB_DOWN);
    for n in 0..28u16 {
        o.push(Named { label: tf!("Volume bar {n}"), sprite: volume_bg(n) });
    }
    pair(&mut o, "Volume thumb", slider_thumb(Sheet::Volume, false), slider_thumb(Sheet::Volume, true));
    for n in 0..28u16 {
        o.push(Named { label: tf!("Balance bar {n}"), sprite: balance_bg(n) });
    }
    pair(&mut o, "Balance thumb", slider_thumb(Sheet::Balance, false), slider_thumb(Sheet::Balance, true));
    one(&mut o, "Stereo, lit", stereo(true));
    one(&mut o, "Stereo, unlit", stereo(false));
    one(&mut o, "Mono, lit", mono(true));
    one(&mut o, "Mono, unlit", mono(false));
    one(&mut o, "Playing", IND_PLAY);
    one(&mut o, "Paused", IND_PAUSE);
    one(&mut o, "Stopped", IND_STOP);
    for (name, is_shuffle) in [("Shuffle", true), ("Repeat", false)] {
        for (on, down) in [(false, false), (false, true), (true, false), (true, true)] {
            let s = if is_shuffle { shuffle(on, down) } else { repeat(on, down) };
            let b = tr(name);
            let state = match (on, down) {
                (false, false) => tr("off"),
                (false, true) => tr("off, pressed"),
                (true, false) => tr("on"),
                (true, true) => tr("on, pressed"),
            };
            o.push(Named { label: tf!("{b}, {state}"), sprite: s });
        }
    }
    for (which, name) in [(0u16, "EQ button"), (1, "PL button")] {
        for (on, down) in [(false, false), (false, true), (true, false), (true, true)] {
            let b = tr(name);
            let state = match (on, down) {
                (false, false) => tr("off"),
                (false, true) => tr("off, pressed"),
                (true, false) => tr("on"),
                (true, true) => tr("on, pressed"),
            };
            o.push(Named { label: tf!("{b}, {state}"), sprite: toggle(which, on, down) });
        }
    }
    one(&mut o, "Equaliser window", EQ_BG);
    one(&mut o, "Equaliser title bar, focused", EQ_TITLE_ON);
    one(&mut o, "Equaliser title bar, not focused", EQ_TITLE_OFF);
    for n in 0..28u16 {
        o.push(Named { label: tf!("Equaliser slider {n}"), sprite: eq_slider(n) });
    }
    pair(&mut o, "Equaliser thumb", eq_thumb(false), eq_thumb(true));
    for (name, f) in [("Equaliser on", eq_on as fn(bool, bool) -> Sprite), ("Equaliser auto", eq_auto)] {
        for (on, down) in [(false, false), (false, true), (true, false), (true, true)] {
            let b = tr(name);
            let state = match (on, down) {
                (false, false) => tr("off"),
                (false, true) => tr("off, pressed"),
                (true, false) => tr("on"),
                (true, true) => tr("on, pressed"),
            };
            o.push(Named { label: tf!("{b}, {state}"), sprite: f(on, down) });
        }
    }
    pair(&mut o, "Presets button", eq_presets(false), eq_presets(true));
    one(&mut o, "Equaliser curve", EQ_GRAPH);
    one(&mut o, "Equaliser preamp line", EQ_PREAMP_LINE);
    for (active, name) in [(true, "focused"), (false, "not focused")] {
        let n = tr(name);
        for (base, s) in [("Playlist top left", PL_CORNER_L), ("Playlist title", PL_TITLE), ("Playlist top tile", PL_TOP_TILE), ("Playlist top right", PL_CORNER_R)] {
            let b = tr(base);
            o.push(Named { label: tf!("{b}, {n}"), sprite: pl_top(s, active) });
        }
    }
    one(&mut o, "Playlist left side", PL_LEFT);
    one(&mut o, "Playlist right side", PL_RIGHT);
    one(&mut o, "Playlist bottom left", PL_BOTTOM_L);
    one(&mut o, "Playlist bottom tile", PL_BOTTOM_TILE);
    one(&mut o, "Playlist bottom right", PL_BOTTOM_R);
    pair(&mut o, "Playlist scroll handle", PL_SCROLL, PL_SCROLL_DOWN);
    one(&mut o, "Playlist shaded left", PL_SHADE_L);
    one(&mut o, "Playlist shaded tile", PL_SHADE_TILE);
    one(&mut o, "Playlist shaded right", PL_SHADE_R);
    o
}

/// The sprites of one sheet.
pub fn sprites_of(sheet: Sheet) -> Vec<Named> {
    all_sprites().into_iter().filter(|n| n.sprite.sheet == sheet).collect()
}

/// The sheet's name as shown.
pub fn sheet_name(sheet: Sheet) -> &'static str {
    match sheet {
        Sheet::Main => tr("Main window"),
        Sheet::CButtons => tr("Buttons"),
        Sheet::TitleBar => tr("Title bars"),
        Sheet::Numbers => tr("Clock digits"),
        Sheet::Text => tr("Small letters"),
        Sheet::PosBar => tr("Position bar"),
        Sheet::Volume => tr("Volume"),
        Sheet::Balance => tr("Balance"),
        Sheet::MonoStereo => tr("Mono and stereo"),
        Sheet::PlayPaus => tr("Play and pause marks"),
        Sheet::ShufRep => tr("Shuffle, repeat, EQ, PL"),
        Sheet::EqMain => tr("Equaliser"),
        Sheet::PlEdit => tr("Playlist"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The preview

/// A sprite put into the preview, where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub sprite: Sprite,
    pub x: i32,
    pub y: i32,
}

/// How big the preview is: the three windows one under another.
pub const PREVIEW_SIZE: (usize, usize) = (275, 348);

struct Canvas<'a> {
    skin: &'a Skin,
    image: Image,
    placed: Vec<Placed>,
}

impl Canvas<'_> {
    fn put(&mut self, s: Sprite, x: i32, y: i32) {
        self.put_part(s, x, y, s.w, s.h);
    }

    /// The left `w` by top `h` of a sprite.
    fn put_part(&mut self, s: Sprite, x: i32, y: i32, w: u16, h: u16) {
        if !self.skin.has(s) {
            return;
        }
        let Some(sheet) = self.skin.sheets.get(&s.sheet) else { return };
        let (w, h) = (w.min(s.w), h.min(s.h));
        for j in 0..usize::from(h) {
            for i in 0..usize::from(w) {
                let (dx, dy) = (x + i as i32, y + j as i32);
                if dx < 0 || dy < 0 || dx as usize >= self.image.w || dy as usize >= self.image.h {
                    continue;
                }
                let p = sheet.px[(usize::from(s.y) + j) * sheet.w + usize::from(s.x) + i];
                self.image.px[dy as usize * self.image.w + dx as usize] = [p[0], p[1], p[2], 255];
            }
        }
        self.placed.push(Placed { sprite: Sprite { w, h, ..s }, x, y });
    }

    fn tile_across(&mut self, s: Sprite, x0: i32, x1: i32, y: i32) {
        let mut x = x0;
        while x < x1 {
            self.put_part(s, x, y, (x1 - x).min(i32::from(s.w)) as u16, s.h);
            x += i32::from(s.w);
        }
    }

    fn tile_down(&mut self, s: Sprite, x: i32, y0: i32, y1: i32) {
        let mut y = y0;
        while y < y1 {
            self.put_part(s, x, y, s.w, (y1 - y).min(i32::from(s.h)) as u16);
            y += i32::from(s.h);
        }
    }

    /// Text in the skin's own small letters.
    fn text(&mut self, text: &str, x: i32, y: i32) {
        for (i, ch) in text.chars().enumerate() {
            self.put(skin::glyph_sprite(ch), x + 5 * i as i32, y);
        }
    }

    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        self.image.rect(x, y, w, h, c);
    }
}

/// LimAmp's three windows (main, equaliser, playlist) as the skin draws them, one under another, and where each sprite
/// went (the last drawn is on top).
pub fn compose_preview(skin: &Skin) -> (Image, Vec<Placed>) {
    use skin::*;
    let mut c = Canvas { skin, image: Image::new(PREVIEW_SIZE.0, PREVIEW_SIZE.1), placed: Vec::new() };
    // The main window.
    c.put(MAIN_BG, 0, 0);
    c.put(TITLE_ON, 0, 0);
    c.put(BTN_MENU, 6, 3);
    c.put(BTN_MINIMISE, 244, 3);
    c.put(BTN_SHADE, 254, 3);
    c.put(BTN_CLOSE, 264, 3);
    c.put(NO_MINUS, 36, 32);
    for (x, d) in [(48, 0u16), (60, 4), (78, 2), (90, 7)] {
        c.put(digit(d), x, 26);
    }
    c.put(IND_PLAY, 26, 28);
    c.text("1. LIMAMP - A SONG (3:07)", 111, 24);
    c.text("128", 111, 43);
    c.text("44", 156, 43);
    c.put(mono(false), 212, 41);
    c.put(stereo(true), 239, 41);
    // The analyser's bars, from the skin's colours.
    c.fill(24, 43, 76, 16, skin.vis[0]);
    for b in 0..19i32 {
        let height = 3 + (b * 7 % 11);
        for row in 0..height {
            c.fill(24 + b * 4, 58 - row, 3, 1, skin.vis[2 + (row as usize).min(15)]);
        }
    }
    c.put(volume_bg(20), 107, 57);
    c.put(slider_thumb(Sheet::Volume, false), 107 + 40, 58);
    c.put(balance_bg(0), 177, 57);
    c.put(slider_thumb(Sheet::Balance, false), 177 + 12, 58);
    c.put(toggle(0, true, false), 219, 58);
    c.put(toggle(1, true, false), 242, 58);
    c.put(POS_BG, 16, 72);
    c.put(POS_THUMB, 16 + 66, 72);
    for i in 0..5u16 {
        c.put(cbutton(i, i == 1), 16 + 23 * i32::from(i), 88);
    }
    c.put(eject(false), 136, 89);
    c.put(shuffle(false, false), 164, 89);
    c.put(repeat(true, false), 210, 89);
    // The equaliser, below it.
    let top = 116;
    c.put(EQ_BG, 0, top);
    c.put(EQ_TITLE_ON, 0, top);
    c.put(BTN_SHADE, 254, top + 3);
    c.put(BTN_CLOSE, 264, top + 3);
    c.put(eq_on(true, false), 14, top + 18);
    c.put(eq_auto(false, false), 39, top + 18);
    c.put(eq_presets(false), 217, top + 18);
    c.put(EQ_GRAPH, 86, top + 17);
    c.put(EQ_PREAMP_LINE, 86, top + 26);
    for n in 0..11i32 {
        let x = if n == 0 { 21 } else { 78 + 18 * (n - 1) };
        let frame = (13 + (n * 5) % 9) as u16;
        c.put(eq_slider(frame), x, top + 38);
        let at = (f32::from(frame) / 27.0 * 52.0) as i32;
        c.put(eq_thumb(false), x + 1, top + 38 + at);
    }
    // The playlist, below that: its frame round a list of three tracks.
    let (top, w, h) = (232, 275, 116);
    c.put(pl_top(PL_CORNER_L, true), 0, top);
    c.tile_across(pl_top(PL_TOP_TILE, true), 25, 87, top);
    c.put(pl_top(PL_TITLE, true), 87, top);
    c.tile_across(pl_top(PL_TOP_TILE, true), 187, 250, top);
    c.put(pl_top(PL_CORNER_R, true), w - 25, top);
    c.tile_down(PL_LEFT, 0, top + 20, top + h - 38);
    c.tile_down(PL_RIGHT, w - 20, top + 20, top + h - 38);
    c.put(PL_BOTTOM_L, 0, top + h - 38);
    c.tile_across(PL_BOTTOM_TILE, 125, w - 150, top + h - 38);
    c.put(PL_BOTTOM_R, w - 150, top + h - 38);
    c.put(PL_SCROLL, w - 15, top + 24);
    let pl = skin.pl;
    c.fill(12, top + 20, w - 32, h - 58, pl.normal_bg);
    c.fill(12, top + 32, w - 32, 8, pl.selected_bg);
    for (i, (line, colour)) in [("1. LIMAMP - A SONG", pl.current), ("2. ANOTHER ONE", pl.normal), ("3. THE THIRD", pl.normal)].into_iter().enumerate() {
        c.image.text(14, top + 22 + 10 * i as i32, line, colour);
    }
    (c.image, c.placed)
}

/// The sprite at a point of the preview (the one drawn last there).
pub fn sprite_at(placed: &[Placed], x: i32, y: i32) -> Option<Placed> {
    placed.iter().rev().find(|p| x >= p.x && y >= p.y && x < p.x + i32::from(p.sprite.w) && y < p.y + i32::from(p.sprite.h)).copied()
}

#[cfg(test)]
#[path = "skin_edit_tests.rs"]
mod tests;

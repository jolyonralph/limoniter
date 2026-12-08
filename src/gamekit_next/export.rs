//! The Next export: a designer's game as generated source (the Next layer, the game's tables as DB lines, and the very
//! same platformer and rules interpreter of `gamekit_zx/asm/game.asm`) that Limoniter's assembler turns into a `.nex`.
//! The source is the person's to keep. The game's own tables are the 48K release's (`game_tables`); what is the Next's
//! own is the look: the tile pictures (4 bits a pixel, palettes of 16 colours), the sprite patterns (16 x 16, 8 bits a
//! pixel, a picture facing the other way kept once and drawn mirrored), the font, and the effects for the AY chip.

use crate::gamekit::game::*;
use crate::gamekit_zx::art::{BUG_A, BUG_B, Frame, PLAYER_STAND, PLAYER_WALK, mirrored};
use crate::gamekit_zx::export::{Export, Limits, PLAYER_CLIMB_A, LIFT_A, PLAYER_CLIMB_B, SPIKE_A, PLAYER_FRAMES, check_limits, db_lines, game_tables, picture_frames, rule_warnings};
use crate::gamekit::bytecode::compile;
use crate::i18n::{tf, tr};
use std::fmt::Write;
use std::path::Path;

/// What the Next release holds: its code is the 48K release's, so the kinds, rooms and actors are the same limits.
pub const MAX_KINDS_NEXT: usize = 32;
pub const MAX_ROOMS_NEXT: usize = 64;
pub const MAX_ACTOR_KINDS_NEXT: usize = 13;
/// The sprite patterns the hardware keeps (8 bits a pixel, 256 bytes each).
pub const MAX_PATTERNS: usize = 64;
/// The pixel value the sprites take as see-through (NextReg $4B's default).
pub const SPRITE_CLEAR: u8 = 0xE3;
/// A colour of a palette that is transparent, in the tilemap (NextReg $4C's default).
pub const TILE_CLEAR: u8 = 15;

const MACHINE: &str = "Next";

/// One of the Next's 256 sprite colours (RRRGGGBB) for a colour, the nearest one; never the see-through value.
pub fn nearest(rgb: [u8; 3]) -> u8 {
    let mut best = (u32::MAX, 0u8);
    for i in 0..=255u8 {
        let c = crate::pixel_editor::next_colour(i);
        let d = |a: u8, b: u8| {
            let d = i32::from(a) - i32::from(b);
            (d * d) as u32
        };
        let dist = d(c.r(), rgb[0]) + d(c.g(), rgb[1]) + d(c.b(), rgb[2]);
        if dist < best.0 && i != SPRITE_CLEAR {
            best = (dist, i);
        }
    }
    best.1
}

/// A colour as the tilemap's palette takes it, 9 bits in two bytes: RRRGGGBB, then the low bit of blue. A value that is
/// the global see-through colour is moved off it.
fn palette_bytes(rgb: [u8; 3]) -> [u8; 2] {
    let [r, g, b] = rgb.map(|c| c >> 5);
    let mut high = r << 5 | g << 2 | b >> 1;
    if high == SPRITE_CLEAR {
        high = 0xE2;
    }
    [high, b & 1]
}

/// The Spectrum's colour for an ink 0 to 7, bright.
fn spectrum_colour(ink: u8) -> [u8; 3] {
    let on = |bit: u8| if ink & bit != 0 { 255 } else { 0 };
    [on(2), on(4), on(1)]
}

/// The tile pictures and their palettes.
pub struct Tiles {
    /// 32 tiles of 32 bytes: 8 rows of 4 bytes, the left pixel in the top nibble.
    pub gfx: Vec<u8>,
    /// Each tile kind's palette, in the top four bits.
    pub attr: Vec<u8>,
    /// The tilemap's 256 colours (16 palettes of 16).
    pub palette: Vec<[u8; 3]>,
}

fn nibbles(pixels: &[u8; 64]) -> Vec<u8> {
    pixels.chunks(2).map(|p| p[0] << 4 | (p[1] & 15)).collect()
}

/// A tile map the release names, if it is one the Next can use.
fn tile_map_of(release: Option<&Release>, folder: Option<&Path>, warnings: &mut Vec<String>) -> Option<crate::tile_map::Project> {
    let file = release.and_then(|r| r.tiles.as_ref()).filter(|f| !f.is_empty())?;
    let Some(folder) = folder else {
        warnings.push(tr("The game isn't saved yet, so its tile map can't be found: the plain look is used.").to_string());
        return None;
    };
    match std::fs::read_to_string(folder.join(file)).map_err(|e| e.to_string()).and_then(|t| crate::tile_map::Project::from_text(&t)) {
        Ok(p) if matches!(p.mode, crate::tile_map::Mode::Bits(4, _)) => Some(p),
        Ok(_) => {
            warnings.push(tf!("The tile map {file} isn't a Next one (4 bits a pixel): the plain look is used."));
            None
        }
        Err(e) => {
            warnings.push(tf!("The tile map {file} can't be read ({e}): the plain look is used."));
            None
        }
    }
}

/// The picture of each tile kind: from the release's tile map (4 bits a pixel, its 16-colour palette), else a plain
/// look made from the kinds' colours, each with an ink of its own in a palette of 14 inks and a black.
pub fn tiles_of(game: &Game, release: Option<&Release>, folder: Option<&Path>, warnings: &mut Vec<String>) -> Tiles {
    let plain = crate::gamekit::sample::starter_tile_map(game);
    let picture = tile_map_of(release, folder, warnings);
    let mut palette = vec![[0u8; 3]; 256];
    let mut next_bank = 0usize;
    if let Some(p) = &picture {
        for (i, c) in p.palette.iter().take(16).enumerate() {
            palette[i] = *c;
        }
        next_bank = 1;
    }
    let mut gfx = Vec::new();
    let mut attr = vec![0u8; MAX_KINDS_NEXT];
    let mut uses_clear = false;
    let mut plain_kinds = 0usize;
    for k in 0..MAX_KINDS_NEXT {
        let in_picture = picture.as_ref().filter(|p| k < p.tiles.len() && k < game.kinds.len());
        if let Some(p) = in_picture {
            let ch = p.tile_char(k, 0);
            let pixels = p.chars.get(ch).map_or([0u8; 64], |c| c.pixels);
            uses_clear |= pixels.contains(&TILE_CLEAR);
            gfx.extend(nibbles(&pixels));
            continue;
        }
        // The plain look: the shape the 48K's plain look has, in the kind's colour.
        if k >= game.kinds.len() {
            gfx.extend([0u8; 32]);
            continue;
        }
        let pixels = if k < plain.tiles.len() { plain.chars.get(plain.tile_char(k, 0)).map_or([0u8; 64], |c| c.pixels) } else { [0u8; 64] };
        let bank = next_bank + plain_kinds / 14;
        let index = 1 + plain_kinds % 14;
        let colour = game.kinds[k].colour;
        palette[bank * 16 + index] = colour;
        attr[k] = (bank as u8) << 4;
        let shape = pixels.map(|v| if v != 0 { index as u8 } else { 0 });
        gfx.extend(nibbles(&shape));
        plain_kinds += 1;
    }
    if uses_clear {
        warnings.push(tf!("The tile map uses colour {TILE_CLEAR} of its palette, which is see-through on the Next: the tiles show what is behind them there."));
    }
    // The letters' palettes: black, and an ink in the Spectrum's bright colours.
    for ink in 0..8usize {
        palette[(8 + ink) * 16 + 1] = spectrum_colour(ink as u8);
    }
    Tiles { gfx, attr, palette }
}

/// The status bar's air bar (a cell with 0 to 8 pixels lit from the left), then the clear tile; 4 bits a pixel.
fn ui_tiles() -> Vec<u8> {
    let mut out = Vec::new();
    for n in 0..=8usize {
        let row: Vec<u8> = (0..4).map(|b| {
            let lit = |x: usize| if x < n { 1u8 } else { 0 };
            lit(b * 2) << 4 | lit(b * 2 + 1)
        }).collect();
        for _ in 0..8 {
            out.extend(&row);
        }
    }
    out.extend(std::iter::repeat_n(0xFFu8, 32));
    out
}

/// The letters ASCII 32 to 127 as the 48K's ROM draws them: ink is colour 1, paper colour 0.
fn font_tiles() -> Vec<u8> {
    let mut out = Vec::new();
    for code in 32u8..=127 {
        let rows = crate::zx_screen::glyph(code as char);
        for bits in rows {
            for pair in 0..4 {
                let px = |x: usize| u8::from(bits & (0x80 >> x) != 0);
                out.push(px(pair * 2) << 4 | px(pair * 2 + 1));
            }
        }
    }
    out
}

// ---------- The sprites ----------

/// A sprite frame as the hardware has it: 16 x 16 pixels, each a colour of the sprite palette or SPRITE_CLEAR.
pub type Pattern = [u8; 256];

pub fn mirror_pattern(p: &Pattern) -> Pattern {
    std::array::from_fn(|i| p[(i / 16) * 16 + 15 - i % 16])
}

/// A plain frame (rows of `x` ink, `o` an opaque dark pixel, `.` see-through) in a colour.
fn plain_pattern<S: AsRef<str>>(rows: &[S], ink: u8) -> Pattern {
    let mut out = [SPRITE_CLEAR; 256];
    for (y, row) in rows.iter().take(16).enumerate() {
        for (x, c) in row.as_ref().chars().take(16).enumerate() {
            out[y * 16 + x] = match c {
                'x' => ink,
                'o' | ' ' => 0,
                _ => SPRITE_CLEAR,
            };
        }
    }
    out
}

/// The frames of a Next picture: 16 by 16 pieces side by side; colours go to the nearest of the palette's 256.
fn next_picture_frames(folder: &Path, file: &str, rounded: &mut bool) -> Result<Vec<Pattern>, String> {
    let bytes = std::fs::read(folder.join(file)).map_err(|e| e.to_string())?;
    let page = crate::paint::files::load(file, bytes)?;
    if page.height != 16 || page.width < 16 || page.width % 16 != 0 {
        return Err(tf!("a sprite picture is 16 high and a whole number of 16 wide frames across (this is {} by {})", page.width, page.height));
    }
    let solid = crate::paint::seethrough::solid(&page);
    let flat = crate::paint::flatten::flatten(&page);
    Ok((0..page.width / 16)
        .map(|f| {
            std::array::from_fn(|i| {
                let (y, x) = (i / 16, i % 16);
                let at = y * page.width + f * 16 + x;
                if !solid[at] {
                    return SPRITE_CLEAR;
                }
                let rgb = [flat.rgb[at][0], flat.rgb[at][1], flat.rgb[at][2]];
                let index = nearest(rgb);
                let got = crate::pixel_editor::next_colour(index);
                *rounded |= (i32::from(got.r()) - i32::from(rgb[0])).abs() > 20 || (i32::from(got.g()) - i32::from(rgb[1])).abs() > 20 || (i32::from(got.b()) - i32::from(rgb[2])).abs() > 20;
                index
            })
        })
        .collect())
}

/// The game's sprite frames (the player's six, then two for each kind of actor) as patterns: from the Next release's
/// pictures where it has them, else the 48K release's, drawn in the kind's colour, else the plain look.
fn frames_of(game: &Game, release: Option<&Release>, zx: Option<&Release>, folder: Option<&Path>, warnings: &mut Vec<String>) -> Vec<Pattern> {
    let player_ink = nearest([255, 255, 85]);
    let mut kinds: Vec<Vec<Pattern>> = Vec::new();
    let mut rounded = false;
    for n in 0..=game.actor_kinds.len() {
        let ink = if n == 0 { player_ink } else { nearest(game.actor_kinds[n - 1].colour) };
        let find = |r: Option<&Release>| r.and_then(|r| r.sprites.get(n)).filter(|f| !f.is_empty()).cloned();
        let mut got = None;
        if let (Some(file), Some(folder)) = (find(release), folder) {
            match next_picture_frames(folder, &file, &mut rounded) {
                Ok(f) if !f.is_empty() => got = Some(f),
                Ok(_) => {}
                Err(e) => warnings.push(tf!("The sprite picture {file} can't be used ({e}): another look is used.")),
            }
        } else if let (Some(file), Some(folder)) = (find(zx), folder) {
            // The 48K's own picture, converted: its ink pixels in the kind's colour.
            match picture_frames(folder, &file) {
                Ok(f) if !f.is_empty() => got = Some(f.iter().map(|rows| plain_pattern(rows, ink)).collect()),
                Ok(_) => {}
                Err(e) => warnings.push(tf!("The sprite picture {file} can't be used ({e}): the plain look is used.")),
            }
        } else if n == 0 && (find(release).is_some() || find(zx).is_some()) {
            warnings.push(tr("The game isn't saved yet, so its sprite pictures can't be found: the plain look is used.").to_string());
        }
        kinds.push(got.unwrap_or_default());
    }
    if rounded {
        warnings.push(tr("A sprite picture has colours the Next's 256 sprite colours (RRRGGGBB) don't hold exactly: they are rounded to the nearest.").to_string());
    }
    let mut frames: Vec<Pattern> = Vec::new();
    let plain = |f: &Frame, ink: u8| plain_pattern(f, ink);
    let player = &kinds[0];
    if player.len() >= PLAYER_FRAMES {
        frames.extend(player.iter().take(PLAYER_FRAMES).copied());
    } else if !player.is_empty() {
        let get = |i: usize| player[i.min(player.len() - 1)];
        let (stand, walk, climb) = (get(0), get(1), get(2));
        frames.extend([stand, walk, mirror_pattern(&stand), mirror_pattern(&walk), climb, mirror_pattern(&climb)]);
    } else {
        let m = |f: &Frame| {
            let rows = mirrored(f);
            plain_pattern(&rows, player_ink)
        };
        frames.extend([plain(&PLAYER_STAND, player_ink), plain(&PLAYER_WALK, player_ink), m(&PLAYER_STAND), m(&PLAYER_WALK), plain(&PLAYER_CLIMB_A, player_ink), plain(&PLAYER_CLIMB_B, player_ink)]);
    }
    for (n, k) in game.actor_kinds.iter().enumerate() {
        let ink = nearest(k.colour);
        let f = &kinds[n + 1];
        if f.is_empty() {
            let (a, b) = if k.lift { (&LIFT_A, &LIFT_A) } else if !k.moves() { (&SPIKE_A, &SPIKE_A) } else { (&BUG_A, &BUG_B) };
            frames.push(plain(a, ink));
            frames.push(plain(b, ink));
        } else {
            frames.push(f[0]);
            frames.push(f[1.min(f.len() - 1)]);
        }
    }
    frames
}

/// The patterns the hardware needs for these frames, and for each frame which pattern and whether it is drawn
/// mirrored: a frame that is another turned round (or the same) is not stored again.
pub fn patterns_of(frames: &[Pattern]) -> (Vec<Pattern>, Vec<u8>) {
    let mut patterns: Vec<Pattern> = Vec::new();
    let mut map = Vec::new();
    for f in frames {
        let mirror = mirror_pattern(f);
        if let Some(j) = patterns.iter().position(|p| p == f) {
            map.push(j as u8);
        } else if let Some(j) = patterns.iter().position(|p| *p == mirror) {
            map.push(j as u8 | 0x80);
        } else {
            map.push(patterns.len() as u8);
            patterns.push(*f);
        }
    }
    (patterns, map)
}

// ---------- Sound ----------

/// An effect's segment: frames, the AY's period, how it moves each frame, 0 tone or 1 noise, the volume (0 to 15).
type Segment = (u8, u16, i16, u8, u8);

/// 0 collect, 1 the exit opens, 2 an extra life, 3 a death, 4 a jump: the 48K's five, for the AY (a tone's period is
/// 1,773,400 / (16 x Hz) cycles of the chip's clock; lower is higher).
fn effects() -> Vec<Vec<Segment>> {
    vec![
        vec![(3, 150, -20, 0, 13), (4, 90, -6, 0, 13)],
        vec![(4, 170, -14, 0, 12), (6, 110, -8, 0, 12)],
        vec![(3, 160, -16, 0, 13), (3, 120, -12, 0, 13), (5, 90, -5, 0, 13)],
        vec![(10, 4, 2, 1, 14)],
        vec![(4, 200, -22, 0, 12)],
    ]
}

fn effect_text() -> String {
    let all = effects();
    let mut out = String::from("effect_table:\n");
    for n in 0..all.len() {
        let _ = writeln!(out, "        dw      effect_{n}");
    }
    for (n, segments) in all.iter().enumerate() {
        let _ = writeln!(out, "effect_{n}:                             ; frames, period, step, kind, volume");
        for (frames, period, step, kind, volume) in segments {
            let _ = writeln!(out, "        db      {frames}\n        dw      {period},{}\n        db      {kind},{volume}", *step as u16);
        }
        out.push_str("        db      0\n");
    }
    out
}

// ---------- The source ----------

/// A table: its label, what it is (a comment), and its bytes as DB lines.
fn rows_of(out: &mut String, label: &str, about: &str, bytes: &[u8], per_line: usize) {
    let _ = writeln!(out, "{label}:{}; {about}", " ".repeat(32usize.saturating_sub(label.len() + 1).max(1)));
    db_lines(out, bytes, per_line);
}

/// The generated source of a game for the ZX Spectrum Next: the tables, the layer, the shared game code, and the
/// `.nex` that is written at the end (named `name`.nex). `folder` is where the game's file is.
pub fn export_named(game: &Game, folder: Option<&Path>, name: &str) -> Result<Export, String> {
    game.check()?;
    let mut warnings = Vec::new();
    check_limits(game, &Limits { machine: MACHINE, kinds: MAX_KINDS_NEXT, rooms: MAX_ROOMS_NEXT, actor_kinds: MAX_ACTOR_KINDS_NEXT })?;
    let program = compile(game).map_err(|errors| errors.join("; "))?;
    rule_warnings(game, &mut warnings, MACHINE);
    let release = game.release("ZX Spectrum Next");
    if release.is_some_and(|r| !r.sounds.is_empty()) {
        warnings.push(tr("The release's sound effect files aren't used yet: the release has its own effects.").to_string());
    }
    let music = crate::gamekit_zx::music::music_for(game, release, folder, &program, crate::chiptrack::z80::Target::Next, &mut warnings)?;
    let game_part = game_tables(game, &program, MACHINE)?;
    let tiles = tiles_of(game, release, folder, &mut warnings);
    let frames = frames_of(game, release, game.release("ZX Spectrum 48K"), folder, &mut warnings);
    let (patterns, map) = patterns_of(&frames);
    if patterns.len() > MAX_PATTERNS {
        return Err(tf!("The Next release holds {MAX_PATTERNS} sprite patterns, this game's pictures need {}.", patterns.len()));
    }
    let mut tables = String::from("\n; ---- the data tables ----\n\n");
    rows_of(&mut tables, "tile_gfx", "32 tile kinds' pictures, 4 bits a pixel", &tiles.gfx, 32);
    rows_of(&mut tables, "tile_attr", "each kind's palette, in the top four bits", &tiles.attr, 16);
    rows_of(&mut tables, "ui_tiles", "the air bar's nine cells (0 to 8 pixels lit), then the clear tile", &ui_tiles(), 32);
    rows_of(&mut tables, "font_tiles", "the letters, ASCII 32 to 127", &font_tiles(), 32);
    let palette: Vec<u8> = tiles.palette.iter().flat_map(|c| palette_bytes(*c)).collect();
    rows_of(&mut tables, "tile_palette", "the tilemap's 256 colours, 9 bits each", &palette, 32);
    let _ = writeln!(tables, "PATTERN_COUNT   equ     {}", patterns.len().max(1));
    let _ = writeln!(tables, "patterns:                               ; 16 x 16 sprite pixels, 256 bytes each; ${SPRITE_CLEAR:02X} is see-through");
    for (n, p) in patterns.iter().enumerate() {
        let _ = writeln!(tables, "        ; pattern {n}");
        db_lines(&mut tables, p, 16);
    }
    if patterns.is_empty() {
        tables.push_str("        ds      256\n");
    }
    rows_of(&mut tables, "frame_pat", "each game frame's pattern; bit 7: drawn mirrored", &map, 16);
    tables.push_str(&effect_text());
    tables.push_str(&game_part);
    if let Some(m) = &music {
        tables.push_str(&m.tables);
    }
    let header = tf!(
        "; {}: the ZX Spectrum Next release of a Limoniter game, made by the game kit's export.\n; This file is yours: the layer (the tilemap, hardware sprites, keys, AY sound), the game's data and the platformer's code\n; are all here, and Limoniter's assembler builds {name}.nex from it (F9 runs it; CSpect or a real Next runs it too).\n; Change the game in the designer and export again to remake it. The game runs at 50 ticks a second whatever the display.\n\n",
        game.name
    );
    let defines = format!("{header}GAME_VARS_SIZE  equ     1700\nGK_AKINDS       equ     {}\nGK_ROOMS        equ     {}\n{}", game.actor_kinds.len(), game.rooms.len(), music.as_ref().map_or("", |m| m.defines.as_str()));
    let mut source = super::game_source(&defines, &tables);
    let _ = write!(source, "\n; ---- the file ----\n\n        SAVENEX OPEN \"{name}.nex\",entry_point,STACK_TOP\n        SAVENEX CORE 3,0,0\n        SAVENEX CFG 0\n        SAVENEX AUTO\n        SAVENEX CLOSE\n");
    Ok(Export { source, warnings })
}

/// The same, for the tests: the file is called `game.nex`.
#[cfg(test)]
pub fn export(game: &Game, folder: Option<&Path>) -> Result<Export, String> {
    export_named(game, folder, "game")
}

/// The game's `.nex`: the source assembled, with what it says about itself.
pub fn build_nex(game: &Game, folder: Option<&Path>, name: &str) -> Result<(Vec<u8>, Export), String> {
    let export = export_named(game, folder, name)?;
    let assembly = crate::asm::assemble(&crate::asm::z80::Z80, Path::new(&format!("{name}.asm")), &export.source, &|path: &Path| Err(tf!("{} isn't one of the game's files", path.display())));
    if let Some(problem) = assembly.problems.first() {
        return Err(tf!("The generated source doesn't assemble (line {}: {}).", problem.line + 1, problem.message));
    }
    let end = assembly.symbols.get("vars_music_end").copied().unwrap_or(0);
    if end >= 0xFB00 {
        return Err(tf!("The game doesn't fit in the Next's 48K memory map: it needs memory to ${end:04X}, and $FB00 is the limit. Use fewer or smaller rooms or actor kinds."));
    }
    let nex = assembly.outputs.into_iter().find(|o| o.name.ends_with(".nex")).map(|o| o.bytes).ok_or_else(|| tr("The source made no .nex.").to_string())?;
    Ok((nex, export))
}

//! The game kit's ZX Spectrum Next release (milestone 3): the same game, the same rules and rooms, tick for tick. The
//! game's own Z80 (`gamekit_zx/asm/game.asm`: the platformer, the moves, the collisions and the bytecode interpreter)
//! and the frame loop and input (`frame.asm`) and status text (`text.asm`) are shared with the 48K release; what
//! is the Next's is a machine layer (`asm/`): the room on the tilemap (8 x 8 tiles of 4 bits a pixel, palettes), the
//! player and actors as hardware sprites (16 x 16, 8 bits a pixel, mirrored by the sprite's attribute), the status bar
//! in the tilemap, 28 MHz, the effects on the AY. Built as a `.nex` from generated source by Limoniter's assembler.
//!
//! No Z80N instructions are used, only the Next's ports, so the release's Z80 also runs on the built-in Spectrum under
//! a test model of those ports (`model`, tests only), which is how the tests check it against the reference.

pub mod export;
#[cfg(test)]
pub(crate) mod model;
#[cfg(test)]
mod tests;

const HEAD: &str = include_str!("asm/head.asm");
const ENGINE: &str = include_str!("asm/engine.asm");
const SCREEN: &str = include_str!("asm/screen.asm");
const SPRITES: &str = include_str!("asm/sprites.asm");
const TAIL: &str = include_str!("asm/tail.asm");

/// A game's source: the layer, the game's data tables, the shared platformer, and the workspace; `defines` come first.
pub fn game_source(defines: &str, tables: &str) -> String {
    let mut out = String::new();
    out.push_str(defines);
    if !defines.contains("\nMUSIC ") {
        out.push_str("MUSIC           equ     0\nMU_NEXT         equ     1\n");
    }
    out.push_str(HEAD);
    out.push_str(tables);
    out.push_str(crate::gamekit_zx::FRAME);
    out.push_str(ENGINE);
    out.push_str(SCREEN);
    out.push_str(crate::gamekit_zx::TEXT);
    out.push_str(SPRITES);
    out.push_str(crate::gamekit_zx::MUSIC);
    out.push_str(crate::gamekit_zx::GAME);
    out.push_str(TAIL);
    out
}

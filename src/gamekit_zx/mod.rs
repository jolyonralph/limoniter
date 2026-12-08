//! The game kit's 48K ZX Spectrum machine layer (milestone 1b): Z80 source (in `asm/`, assembled by Limoniter's own
//! assembler) that draws a room of tiles with their colours, draws flicker-free masked sprites, reads the keys and
//! joysticks, plays beeper effects and runs the frame loop; the data tables it reads (see DATA.md), written here
//! from simple test art; a demo game on top; and the release: a tape with a BASIC loader, a loading screen and the
//! code. `harness` (in the tests) runs it headless on the built-in Spectrum and reads its variables by label.

pub(crate) mod art;
pub mod export;
pub(crate) mod music;
mod release;
#[cfg(test)]
pub(crate) mod harness;
#[cfg(test)]
pub(crate) mod game_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod music_tests;

#[allow(unused_imports)]
pub use art::{Art, demo_art};
#[allow(unused_imports)]
pub use release::{loading_screen, release_tap};

const HEAD: &str = include_str!("asm/head.asm");
pub(crate) const FRAME: &str = include_str!("asm/frame.asm");
const ENGINE: &str = include_str!("asm/engine.asm");
const SCREEN: &str = include_str!("asm/screen.asm");
pub(crate) const TEXT: &str = include_str!("asm/text.asm");
const SPRITES: &str = include_str!("asm/sprites.asm");
pub(crate) const MUSIC: &str = include_str!("asm/music.asm");
const DEMO: &str = include_str!("asm/demo.asm");
pub(crate) const GAME: &str = include_str!("asm/game.asm");
const TAIL: &str = include_str!("asm/tail.asm");

/// The whole program as one source: the layer's head, the data tables (`art`), the engine, the game's own code
/// (`game`: it defines `game_init` and `game_tick`), and the workspace. The tables come first, so the tile pictures
/// are at $8000 and the tile colours follow them on the same 256-byte boundary, as the engine expects.
pub fn source(art: &Art, game: &str, defines: &str) -> String {
    let mut out = String::new();
    out.push_str(defines);
    if !defines.contains("\nMUSIC ") {
        out.push_str("MUSIC           equ     0\n");
    }
    if !defines.contains("GAME_VARS_SIZE") {
        out.push_str("GAME_VARS_SIZE  equ     64\n");
    }
    out.push_str(HEAD);
    out.push_str(&art.assembly());
    out.push_str(FRAME);
    out.push_str(ENGINE);
    out.push_str(SCREEN);
    out.push_str(TEXT);
    out.push_str(SPRITES);
    out.push_str(MUSIC);
    out.push_str(game);
    out.push_str(TAIL);
    out
}

/// A game's source: the layer, the game's data tables (`tables`, which begin with the tile pictures), the platformer's
/// code, and the workspace; `defines` come first.
pub fn game_source(defines: &str, tables: &str) -> String {
    let mut out = String::new();
    out.push_str(defines);
    if !defines.contains("\nMUSIC ") {
        out.push_str("MUSIC           equ     0\n");
    }
    out.push_str(HEAD);
    out.push_str(tables);
    out.push_str(FRAME);
    out.push_str(ENGINE);
    out.push_str(SCREEN);
    out.push_str(TEXT);
    out.push_str(SPRITES);
    out.push_str(MUSIC);
    out.push_str(GAME);
    out.push_str(TAIL);
    out
}

/// The demo's source with `enemies` bugs patrolling (0 to 9): one file, which F9 builds and runs.
pub fn demo_source(enemies: usize) -> String {
    let banner = "; Limoniter game kit: the 48K ZX Spectrum machine layer with a demo on it. Q A O P and space move the\n; player (or the cursor keys, or a Kempston joystick); the diamonds are picked up; the bugs patrol. Everything\n; below is the layer's own source (Apache-2.0): tiles, a room, sprites and effects at the top, then the code.\n\n";
    source(&demo_art(), DEMO, &format!("{banner}DEMO_ENEMIES    equ     {}\n", enemies.min(9)))
}

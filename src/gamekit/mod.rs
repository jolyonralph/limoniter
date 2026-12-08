//! The game kit's core: the game file, its designer in a tab, the reference rules and Play. One machine-neutral game
//! (rooms of tile kinds, actors, moves, rules) that releases for each machine are built from; see GAMEKIT-RULES.md.

pub mod bytecode;
pub mod game;
pub mod lang;
pub mod play;
pub mod play_sound;
pub mod play_ui;
pub mod rules;
pub mod rules_ui;
pub mod sample;
pub mod sim;
pub mod tab;
pub mod ui;

#[cfg(test)]
mod behaviour_tests;
#[cfg(test)]
mod designer_tests;
#[cfg(test)]
mod lang_tests;
#[cfg(test)]
mod tests;

//! The AA chips, which Commodore's advertisements called AGA, and the Amiga 1200 around them: Alice, which is ECS's
//! Agnus with a wider bus (`crate::agnus`), Lisa in Denise's place, and Paula as she always was.

mod big;
pub mod board;
pub mod codec;
pub mod gayle;
pub mod lisa;
pub mod machine;
pub mod scsi;

#[cfg(test)]
mod tests;

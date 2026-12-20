//! The sound engine: it plays notes, from a song or as they're pressed, through instruments and a small mixer. The
//! same code makes what's heard from the speakers and what's written to a file.
//!
//! The speakers' thread must never be kept waiting, or the sound breaks up. So nothing it runs waits for a lock, asks
//! for memory, gives memory back or touches a file:
//! - The window sends it small orders (`command`) through a ring of atomics (`ring`).
//! - A MIDI keyboard's thread sends its notes by a ring of its own (`live`), past the window.
//! - A song or a set of instruments is made by the window and handed over whole (`handover`); the old one comes back
//!   the same way, for the window to free.
//! - Everything it needs while playing (voices, buffers) is made before it starts.
//!
//! `tests` runs it under a counting allocator, so breaking the rule fails a test.

mod command;
pub mod delay;
pub mod drums;
pub mod effects;
mod handover;
pub mod instrument;
pub mod lately;
pub mod live;
mod mixer;
pub mod player;
pub mod remote;
pub mod ring;
pub mod song;
pub mod speakers;
pub mod tape;

#[cfg(test)]
pub mod tests;

/// The most notes sounding at once. One more and the least missed of them is faded out.
pub const VOICES: usize = 128;
/// Places for notes: the ones sounding, and as many again being faded out to make room.
pub const SLOTS: usize = VOICES * 2;
/// The most instruments at once, each with its own level and pan.
pub const MAX_PARTS: usize = 64;
/// The most samples made in one go. A bigger block from the system is made in pieces.
pub const MAX_BLOCK: usize = 1024;
/// How long a note taken away early takes to fade, so it can't click.
pub const FADE_SECONDS: f64 = 0.005;

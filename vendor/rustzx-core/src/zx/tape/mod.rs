mod empty;
mod tap;

pub use empty::Empty;
pub use tap::Tap;

use crate::{
    host::{LoadableAsset, SeekableAsset},
    Result,
};

use enum_dispatch::enum_dispatch;

#[allow(clippy::large_enum_variant)]
#[enum_dispatch(TapeImpl)]
pub enum ZXTape<A: LoadableAsset + SeekableAsset> {
    Tap(Tap<A>),
    Empty(Empty),
}

impl<A: LoadableAsset + SeekableAsset> Default for ZXTape<A> {
    fn default() -> Self {
        Self::Empty(Empty)
    }
}

/// Where a tape has got to (added for Limoniter's tape browser).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapePosition {
    /// Blocks begun since the tape was rewound: the one being played, or taken by a fast load, is the last of them.
    pub blocks_begun: usize,
    /// Whether the tape is playing, rather than stopped or at its end.
    pub running: bool,
    /// T-states played since that block began: its pilot tone, sync pulses, data and the pause after it.
    pub clocks: usize,
    /// Bytes of it read so far, and its length.
    pub bytes_read: usize,
    pub block_size: usize,
    /// Whether a fast load took it whole, rather than it being played.
    pub fast_loaded: bool,
}

#[enum_dispatch]
pub trait TapeImpl {
    fn can_fast_load(&self) -> bool;
    /// Readies the block a fast load takes whole: the one whose pilot tone is playing, from its start, else the next.
    /// A tape that was playing carries on after it. Returns false at the end of the tape.
    fn take_block(&mut self) -> Result<bool>;
    /// Returns byte of current block or `None` if block has ended
    fn next_block_byte(&mut self) -> Result<Option<u8>>;
    /// Loads next block. Returns false if end of the tape is reached
    fn next_block(&mut self) -> Result<bool>;
    /// Returns current tape (`ear`) bit
    fn current_bit(&self) -> bool;
    /// Perform tape processing emulation within `clocks` time limit
    fn process_clocks(&mut self, clocks: usize) -> Result<()>;
    /// How many blocks have been begun since the tape was rewound (the one being played is the last of them)
    fn blocks_begun(&self) -> usize;
    /// Where the tape has got to.
    fn position(&self) -> TapePosition;
    /// Whether the tape is playing, rather than stopped
    fn is_running(&self) -> bool;
    fn stop(&mut self);
    fn play(&mut self);
    /// Rewinds tape content to the beginning
    fn rewind(&mut self) -> Result<()>;
}

use crate::{
    error::TapeLoadError,
    host::{LoadableAsset, SeekFrom, SeekableAsset},
    zx::tape::{TapeImpl, TapePosition},
    Result,
};

const PILOT_LENGTH: usize = 2168;
const PILOT_PULSES_HEADER: usize = 8063;
const PILOT_PULSES_DATA: usize = 3223;
const SYNC1_LENGTH: usize = 667;
const SYNC2_LENGTH: usize = 735;
const BIT_ONE_LENGTH: usize = 1710;
const BIT_ZERO_LENGTH: usize = 855;
const PAUSE_LENGTH: usize = 3_500_000;
/// A moment of quiet before the first block, as a real tape has: the ROM's loader, waiting for the pilot tone, comes
/// back round to LD-BREAK, where a fast load can take the first block too (added for Limoniter).
const LEADING_QUIET: usize = 3_500_000 / 4;
const BUFFER_SIZE: usize = 128;

#[derive(PartialEq, Eq, Clone, Copy)]
enum TapeState {
    Stop,
    Play,
    Pilot { pulses_left: usize },
    Sync,
    NextByte,
    NextBit { mask: u8 },
    BitHalf { half_bit_delay: usize, mask: u8 },
    Pause,
}

pub struct Tap<A: LoadableAsset + SeekableAsset> {
    asset: A,
    state: TapeState,
    prev_state: TapeState,
    buffer: [u8; BUFFER_SIZE],
    buffer_offset: usize,
    block_bytes_read: usize,
    current_block_size: Option<usize>,
    tape_ended: bool,
    // How many blocks have been begun since the tape was last rewound, played or taken by a fast load.
    blocks_begun: usize,
    // The T-states played since the block being played began, and whether a fast load took it whole instead.
    block_clocks: usize,
    fast_loaded: bool,
    // Non-fastload related fields
    curr_bit: bool,
    curr_byte: u8,
    delay: usize,
}

impl<A: LoadableAsset + SeekableAsset> Tap<A> {
    pub fn from_asset(asset: A) -> Result<Self> {
        let tap = Self {
            prev_state: TapeState::Stop,
            state: TapeState::Stop,
            curr_bit: false,
            curr_byte: 0x00,
            buffer: [0u8; BUFFER_SIZE],
            buffer_offset: 0,
            block_bytes_read: 0,
            current_block_size: None,
            delay: 0,
            asset,
            tape_ended: false,
            blocks_begun: 0,
            block_clocks: 0,
            fast_loaded: false,
        };
        Ok(tap)
    }
}

impl<A: LoadableAsset + SeekableAsset> TapeImpl for Tap<A> {
    fn can_fast_load(&self) -> bool {
        // Stopped, as rustzx had it; or playing but not yet into a block's data (between blocks, or in a block's
        // pilot tone), so the ROM's loader can take the next block at once while a custom loader still hears the
        // tape play (added for Limoniter).
        matches!(self.state, TapeState::Stop | TapeState::Play | TapeState::Pilot { .. })
    }

    fn take_block(&mut self) -> Result<bool> {
        let playing = self.state != TapeState::Stop;
        // A block whose pilot tone is playing hasn't had its data begun: it's taken from its start. Its first bytes
        // are still in the buffer, so reading them again needs nothing more from the asset.
        let taken = if matches!(self.state, TapeState::Pilot { .. }) && self.buffer_offset == 0 && self.current_block_size.is_some() {
            self.block_bytes_read = 0;
            true
        } else {
            self.next_block()?
        };
        // At the end of the tape, the last block keeps what it was.
        if taken {
            self.fast_loaded = true;
        }
        if playing {
            // The tape carries on from the end of the block taken, with the usual pause before the next: a loader
            // asking for it meanwhile takes that at once too, and a custom loader hears it play.
            self.state = if taken { TapeState::Play } else { TapeState::Stop };
            self.delay = if taken { PAUSE_LENGTH } else { 0 };
        }
        Ok(taken)
    }

    fn next_block_byte(&mut self) -> Result<Option<u8>> {
        if self.tape_ended {
            return Ok(None);
        }

        if let Some(block_size) = self.current_block_size {
            if self.block_bytes_read >= block_size {
                return Ok(None);
            }

            let mut buffer_read_pos = self.block_bytes_read - self.buffer_offset;

            // Read new buffer if required
            if buffer_read_pos >= BUFFER_SIZE {
                let bytes_to_read =
                    (block_size - self.buffer_offset - BUFFER_SIZE).min(BUFFER_SIZE);
                self.asset.read_exact(&mut self.buffer[0..bytes_to_read])?;
                self.buffer_offset += BUFFER_SIZE;
                buffer_read_pos = 0;
            }

            // Check last byte in block
            if self.block_bytes_read >= block_size {
                self.current_block_size = None;
                self.block_bytes_read = 0;
                return Ok(None);
            }

            // Perform actual read and advance position
            let result = self.buffer[buffer_read_pos];
            self.block_bytes_read += 1;
            return Ok(Some(result));
        }

        Ok(None)
    }

    fn next_block(&mut self) -> Result<bool> {
        if self.tape_ended {
            return Ok(false);
        }

        // Skip leftovers from the previous block
        while self.next_block_byte()?.is_some() {}

        let mut block_size_buffer = [0u8; 2];
        if self.asset.read_exact(&mut block_size_buffer).is_err() {
            self.tape_ended = true;
            return Ok(false);
        }
        let block_size = u16::from_le_bytes(block_size_buffer) as usize;
        let block_bytes_to_read = block_size.min(BUFFER_SIZE);
        self.asset
            .read_exact(&mut self.buffer[0..block_bytes_to_read])?;

        self.buffer_offset = 0;
        self.block_bytes_read = 0;
        self.current_block_size = Some(block_size);
        self.blocks_begun += 1;
        self.block_clocks = 0;
        self.fast_loaded = false;

        Ok(true)
    }

    fn current_bit(&self) -> bool {
        self.curr_bit
    }

    fn process_clocks(&mut self, clocks: usize) -> Result<()> {
        if self.state == TapeState::Stop {
            return Ok(());
        }
        self.block_clocks = self.block_clocks.saturating_add(clocks);

        if self.delay > 0 {
            if clocks > self.delay {
                self.delay = 0;
            } else {
                self.delay -= clocks;
            }
            return Ok(());
        }

        'state_machine: loop {
            match self.state {
                TapeState::Stop => {
                    // Reset tape but leave in Stopped state
                    self.rewind()?;
                    self.state = TapeState::Stop;
                    break 'state_machine;
                }
                TapeState::Play => {
                    if !self.next_block()? {
                        // The tape stays at its end, rather than rewinding as rustzx had it, so where it got to can
                        // still be shown (Limoniter's tape browser).
                        self.state = TapeState::Stop;
                        self.prev_state = TapeState::Stop;
                        break 'state_machine;
                    } else {
                        let first_byte = self
                            .next_block_byte()?
                            .ok_or(TapeLoadError::InvalidTapFile)?;

                        // Select appropriate pulse count for Pilot sequence
                        let pulses_left = if first_byte == 0x00 {
                            PILOT_PULSES_HEADER
                        } else {
                            PILOT_PULSES_DATA
                        };
                        self.curr_byte = first_byte;
                        self.curr_bit = true;
                        self.delay = PILOT_LENGTH;
                        self.state = TapeState::Pilot { pulses_left };
                        break 'state_machine;
                    }
                }
                TapeState::Pilot { mut pulses_left } => {
                    self.curr_bit = !self.curr_bit;
                    pulses_left -= 1;
                    if pulses_left == 0 {
                        self.delay = SYNC1_LENGTH;
                        self.state = TapeState::Sync;
                    } else {
                        self.delay = PILOT_LENGTH;
                        self.state = TapeState::Pilot { pulses_left };
                    }
                    break 'state_machine;
                }
                TapeState::Sync => {
                    self.curr_bit = !self.curr_bit;
                    self.delay = SYNC2_LENGTH;
                    self.state = TapeState::NextBit { mask: 0x80 };
                    break 'state_machine;
                }
                TapeState::NextByte => {
                    self.state = if let Some(byte) = self.next_block_byte()? {
                        self.curr_byte = byte;
                        TapeState::NextBit { mask: 0x80 }
                    } else {
                        TapeState::Pause
                    }
                }
                TapeState::NextBit { mask } => {
                    self.curr_bit = !self.curr_bit;
                    if (self.curr_byte & mask) == 0 {
                        self.delay = BIT_ZERO_LENGTH;
                        self.state = TapeState::BitHalf {
                            half_bit_delay: BIT_ZERO_LENGTH,
                            mask,
                        };
                    } else {
                        self.delay = BIT_ONE_LENGTH;
                        self.state = TapeState::BitHalf {
                            half_bit_delay: BIT_ONE_LENGTH,
                            mask,
                        };
                    };
                    break 'state_machine;
                }
                TapeState::BitHalf {
                    half_bit_delay,
                    mut mask,
                } => {
                    self.curr_bit = !self.curr_bit;
                    self.delay = half_bit_delay;
                    mask >>= 1;
                    self.state = if mask == 0 {
                        TapeState::NextByte
                    } else {
                        TapeState::NextBit { mask }
                    };
                    break 'state_machine;
                }
                TapeState::Pause => {
                    self.curr_bit = !self.curr_bit;
                    self.delay = PAUSE_LENGTH;
                    // Next block or end of the tape
                    self.state = TapeState::Play;
                    break 'state_machine;
                }
            }
        }

        Ok(())
    }

    fn blocks_begun(&self) -> usize {
        self.blocks_begun
    }

    fn position(&self) -> TapePosition {
        TapePosition {
            blocks_begun: self.blocks_begun,
            running: self.state != TapeState::Stop,
            clocks: self.block_clocks,
            bytes_read: self.block_bytes_read,
            block_size: self.current_block_size.unwrap_or(0),
            fast_loaded: self.fast_loaded,
        }
    }

    fn is_running(&self) -> bool {
        self.state != TapeState::Stop
    }

    fn stop(&mut self) {
        let state = self.state;
        self.prev_state = state;
        self.state = TapeState::Stop;
    }

    fn play(&mut self) {
        if self.state == TapeState::Stop {
            if self.prev_state == TapeState::Stop {
                self.state = TapeState::Play;
                if self.blocks_begun == 0 {
                    self.delay = LEADING_QUIET;
                }
            } else {
                self.state = self.prev_state;
            }
        }
    }

    fn rewind(&mut self) -> Result<()> {
        self.curr_bit = false;
        self.curr_byte = 0x00;
        self.block_bytes_read = 0;
        self.buffer_offset = 0;
        self.current_block_size = None;
        self.delay = 0;
        self.asset.seek(SeekFrom::Start(0))?;
        self.tape_ended = false;
        self.blocks_begun = 0;
        self.block_clocks = 0;
        self.fast_loaded = false;
        Ok(())
    }
}

//! Accelerators: a 68030 with its MMU, a 68040 or 68060 with that and an FPU, or a 68LC060 with no FPU, in place of the
//! processor a machine came with, at a rate of its own, with memory of its own. The chips keep to their own clock, so everything of theirs is as slow
//! to reach as it ever was.

use limoniter_m68030::{Fpu, Model, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Chip {
    M68030,
    M68040,
    M68060,
    M68Lc060,
}

/// How fast one goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Speed {
    /// So many megahertz.
    At(u32),
    /// As fast as the computer can run it: whoever runs the machine says how long each frame took it (`Pace::tune`).
    Unlimited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Accelerator {
    pub chip: Chip,
    pub speed: Speed,
}

/// The processor's clocks for its own memory: a read, a write, and sixteen bytes at once either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Costs {
    pub read: u32,
    pub write: u32,
    pub line: u32,
}

impl Accelerator {
    pub const ALL: [Accelerator; 14] = [
        Accelerator::m68030(25),
        Accelerator::m68030(33),
        Accelerator::m68030(40),
        Accelerator::m68030(50),
        Accelerator { chip: Chip::M68030, speed: Speed::Unlimited },
        Accelerator::m68040(25),
        Accelerator::m68040(33),
        Accelerator::m68040(40),
        Accelerator { chip: Chip::M68040, speed: Speed::Unlimited },
        Accelerator::m68060(50),
        Accelerator::m68060(66),
        Accelerator { chip: Chip::M68060, speed: Speed::Unlimited },
        Accelerator { chip: Chip::M68Lc060, speed: Speed::At(75) },
        Accelerator { chip: Chip::M68Lc060, speed: Speed::Unlimited },
    ];

    pub const fn m68030(megahertz: u32) -> Accelerator {
        Accelerator { chip: Chip::M68030, speed: Speed::At(megahertz) }
    }

    pub const fn m68040(megahertz: u32) -> Accelerator {
        Accelerator { chip: Chip::M68040, speed: Speed::At(megahertz) }
    }

    pub const fn m68060(megahertz: u32) -> Accelerator {
        Accelerator { chip: Chip::M68060, speed: Speed::At(megahertz) }
    }

    pub fn is_unlimited(self) -> bool {
        self.speed == Speed::Unlimited
    }

    /// Its processor, before its reset.
    pub fn processor(self) -> State {
        let (model, float) = match self.chip {
            Chip::M68030 => (Model::M68030, false),
            Chip::M68040 => (Model::M68040, true),
            Chip::M68060 => (Model::M68060, true),
            Chip::M68Lc060 => (Model::M68060, false),
        };
        let mut state = State { model, fpu: float.then(|| Box::new(Fpu::default())), ..State::default() };
        state.sixty.card = 0xF8_0000..0x100_0000;
        state
    }

    fn hz(self) -> u32 {
        match self.speed {
            Speed::At(megahertz) => megahertz * 1_000_000,
            // Where it begins.
            Speed::Unlimited => 50_000_000,
        }
    }

    /// At a rate. (Chosen: 60 ns RAM, 100 ns for the whole of a read and 80 for a write, and 40 for each long word that
    /// follows straight on from another; one with no limit doesn't wait for it.)
    pub fn memory(self, hz: u32) -> Costs {
        if self.is_unlimited() {
            return Costs { read: 2, write: 2, line: 5 };
        }
        let clocks = |ns: u64| (u64::from(hz) * ns).div_ceil(1_000_000_000) as u32;
        let least = if self.chip == Chip::M68030 { 3 } else { 2 };
        let read = clocks(100).max(least);
        Costs { read, write: clocks(80).max(least), line: read + 3 * clocks(40) }
    }
}

/// A ROM on a card: where it is, and its long words.
#[derive(Clone, Debug, Default)]
pub struct CardRom {
    at: u32,
    longs: Vec<u32>,
}

impl CardRom {
    /// All that's in it.
    pub fn bytes(&self) -> Vec<u8> {
        self.longs.iter().flat_map(|long| long.to_be_bytes()).collect()
    }

    pub fn new(at: u32, bytes: &[u8]) -> CardRom {
        CardRom { at, longs: bytes.chunks(4).map(|long| long.iter().zip([24, 16, 8, 0]).map(|(&byte, up)| u32::from(byte) << up).sum()).collect() }
    }

    /// The long word with an address in it, if it's there.
    pub fn long(&self, address: u32) -> Option<u32> {
        self.longs.get(address.wrapping_sub(self.at) as usize >> 2).copied()
    }
}

/// The least and most a processor with no limit goes at.
const SLOWEST: u32 = 25_000_000;
const FASTEST: u32 = 2_000_000_000;

/// A processor's clock beside a board's.
#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Pace {
    pub hz: u32,
    board_hz: f64,
    /// The board's clocks in one of the processor's.
    rate: f64,
    /// A moment by both, from which they're counted.
    clock: u64,
    at: u64,
    /// Clocks passed over, the processor being stopped until an interrupt.
    pub asleep: u64,
    /// What `clock` and `asleep` were when it was last tuned.
    tuned: (u64, u64),
}

impl Pace {
    pub fn new(hz: u32, board_hz: f64) -> Pace {
        Pace { hz, board_hz, rate: board_hz / f64::from(hz), clock: 0, at: 0, asleep: 0, tuned: (0, 0) }
    }

    pub fn of(accelerator: Accelerator, board_hz: f64) -> Pace {
        Pace::new(accelerator.hz(), board_hz)
    }

    /// The board's clock at one of the processor's, begun and ended.
    #[inline(always)]
    pub fn board(&self, clock: u64) -> u64 {
        self.at + (clock.saturating_sub(self.clock) as f64 * self.rate) as u64
    }

    /// With what's left over of one.
    #[inline(always)]
    pub fn board_at(&self, clock: u64) -> f64 {
        self.at as f64 + clock.saturating_sub(self.clock) as f64 * self.rate
    }

    #[inline(always)]
    pub fn board_after(&self, clock: u64) -> u64 {
        self.at + (clock.saturating_sub(self.clock) as f64 * self.rate).ceil() as u64
    }

    /// The processor's clock when the board's comes to this, rounded up.
    #[inline(always)]
    pub fn processor(&self, board: u64) -> u64 {
        self.clock + (board.saturating_sub(self.at) as f64 / self.rate).ceil() as u64
    }

    /// The processor's clocks in so many of the board's, rounded up.
    pub fn clocks(&self, board: f64) -> u32 {
        (board / self.rate).ceil() as u32
    }

    /// Another rate from one of the processor's clocks on.
    pub fn set(&mut self, hz: u32, clock: u64) {
        (self.at, self.clock) = (self.board(clock), clock);
        (self.hz, self.rate) = (hz, self.board_hz / f64::from(hz));
    }

    /// With no limit: told how long what's been done since the last time took, and how long it should have, it goes
    /// faster or slower from here. A fifth of the time is left over, for the picture and whatever else is running.
    pub fn tune(&mut self, clock: u64, took: f64, meant: f64) {
        let all = clock.saturating_sub(self.tuned.0);
        let slept = self.asleep.saturating_sub(self.tuned.1);
        self.tuned = (clock, self.asleep);
        if all == 0 || meant <= 0.0 {
            return;
        }
        let room = 0.8 * meant / took.max(1e-6);
        let by = if room < 1.0 {
            room.max(0.5)
        } else if slept < all / 2 {
            room.min(1.1)
        } else {
            // One that's mostly asleep says nothing of how fast it could go.
            return;
        };
        self.set((f64::from(self.hz) * by).clamp(f64::from(SLOWEST), f64::from(FASTEST)) as u32, clock);
    }
}

/// What a board of so many megabytes of fast RAM says it is to who asks for expansion boards, a nibble to a byte's upper
/// half. All but the first two are the other way up.
pub fn board_says(megabytes: usize, address: u32) -> u8 {
    let size = [0, 5, 6, 0, 7, 0, 0, 0, 0].get(megabytes).copied().unwrap_or(0);
    // Memory for the system's list, of that size; product 1; a maker's number nobody has.
    let nibble = match address & 0xFE {
        0x00 => 0xE,
        0x02 => size,
        0x06 => !1,
        0x08 => !0xC,
        0x10..=0x16 => !(0x07DBu16 >> (12 - (address & 6) * 2)) as u8,
        0x40 | 0x42 => 0,
        _ => 0xF,
    };
    nibble << 4 | 0xF
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pace_goes_there_and_back() {
        // An A1200's own: four to a colour clock, exactly.
        let own = Pace::new(4 * 3_546_895, 3_546_895.0);
        for clock in [0, 1, 3, 4, 5, 1_000_003, 1 << 40] {
            assert_eq!((own.board(clock), own.board_after(clock)), (clock / 4, clock.div_ceil(4)));
            assert_eq!(own.processor(clock), clock * 4);
        }
        let mut fast = Pace::of(Accelerator::m68030(50), 3_546_895.0);
        let there = fast.board(1_000_000);
        fast.set(25_000_000, 1_000_000);
        assert_eq!(fast.board(1_000_000), there, "nothing jumps when the rate changes");
        assert_eq!(fast.board(1_000_000 + 25_000_000), there + 3_546_895);
    }

    #[test]
    fn one_with_no_limit_finds_its_rate() {
        let mut pace = Pace::of(Accelerator { chip: Chip::M68030, speed: Speed::Unlimited }, 1e7);
        let mut clock = 0;
        // A computer that runs 200 million clocks in a second, and the chips in a third of the time there is.
        for _ in 0..200 {
            let clocks = u64::from(pace.hz) / 50;
            clock += clocks;
            pace.tune(clock, 0.02 / 3.0 + clocks as f64 / 2e8, 0.02);
        }
        assert!((85_000_000..100_000_000).contains(&pace.hz), "{}", pace.hz);
        // Asleep, it stays as it was.
        let was = pace.hz;
        clock += 1_000_000;
        pace.asleep += 900_000;
        pace.tune(clock, 0.001, 0.02);
        assert_eq!(pace.hz, was);
    }

    #[test]
    fn memory_is_slower_in_clocks_the_faster_it_goes() {
        let clocks = [25, 33, 40, 50].map(|mhz| Accelerator::m68030(mhz).memory(mhz * 1_000_000)).map(|c| (c.read, c.write));
        assert_eq!(clocks, [(3, 3), (4, 3), (4, 4), (5, 4)]);
        let clocks = [25, 33, 40].map(|mhz| Accelerator::m68040(mhz).memory(mhz * 1_000_000)).map(|c| (c.read, c.write, c.line));
        assert_eq!(clocks, [(3, 2, 6), (4, 3, 10), (4, 4, 10)]);
        let clocks = [50, 66].map(|mhz| Accelerator::m68060(mhz).memory(mhz * 1_000_000)).map(|c| (c.read, c.write, c.line));
        assert_eq!(clocks, [(5, 4, 11), (7, 6, 16)]);
    }
}

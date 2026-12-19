//! The last moment of what the engine made, for a window to draw. The sound thread writes it as it goes and waits for
//! nobody; the window may catch it half written, which no eye can tell.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// How many samples are kept: a sixth of a second at 48,000 a second.
pub const KEPT: usize = 8192;

/// Both sides together, round and round.
pub struct Lately {
    samples: Box<[AtomicU32]>,
    /// Where the next one goes.
    next: AtomicUsize,
}

impl Default for Lately {
    fn default() -> Lately {
        Lately { samples: (0..KEPT).map(|_| AtomicU32::new(0)).collect(), next: AtomicUsize::new(0) }
    }
}

impl Lately {
    pub(super) fn add(&self, left: &[f32], right: &[f32]) {
        let mut next = self.next.load(Ordering::Relaxed);
        for (l, r) in left.iter().zip(right) {
            self.samples[next].store(((l + r) * 0.5).to_bits(), Ordering::Relaxed);
            next = (next + 1) % KEPT;
        }
        self.next.store(next, Ordering::Release);
    }

    /// The newest samples, the last of them the newest of all.
    pub fn read(&self, out: &mut [f32]) {
        let next = self.next.load(Ordering::Acquire);
        let n = out.len().min(KEPT);
        let from = out.len() - n;
        out[..from].fill(0.0);
        for (i, out) in out[from..].iter_mut().enumerate() {
            *out = f32::from_bits(self.samples[(next + KEPT - n + i) % KEPT].load(Ordering::Relaxed));
        }
    }
}

//! A queue of samples from one writer (the mixing thread) to one reader (a device's callback) that neither waits on,
//! locks or allocates: each sample is kept as the bits of an f32 in an atomic, and the two ends move by atomics of
//! their own, the writer's published only after the samples it covers are written.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub struct SampleRing {
    slots: Box<[AtomicU32]>,
    /// Samples written and read since the start; their difference is how many are waiting.
    written: AtomicUsize,
    read: AtomicUsize,
}

impl SampleRing {
    /// A ring holding up to `capacity` samples.
    pub fn new(capacity: usize) -> SampleRing {
        SampleRing { slots: (0..capacity.max(1)).map(|_| AtomicU32::new(0)).collect(), written: AtomicUsize::new(0), read: AtomicUsize::new(0) }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// How many samples are waiting to be read.
    pub fn len(&self) -> usize {
        self.written.load(Ordering::Acquire).wrapping_sub(self.read.load(Ordering::Acquire))
    }

    /// Writes as many of `samples` as there's room for, and says how many that was. The writer's side only.
    pub fn push(&self, samples: &[f32]) -> usize {
        let w = self.written.load(Ordering::Relaxed);
        let r = self.read.load(Ordering::Acquire);
        let room = self.capacity() - w.wrapping_sub(r).min(self.capacity());
        let n = samples.len().min(room);
        let cap = self.capacity();
        for (i, s) in samples[..n].iter().enumerate() {
            self.slots[(w.wrapping_add(i)) % cap].store(s.to_bits(), Ordering::Relaxed);
        }
        self.written.store(w.wrapping_add(n), Ordering::Release);
        n
    }

    /// Reads into `out` as many samples as are waiting, and says how many that was. The reader's side only.
    pub fn pop(&self, out: &mut [f32]) -> usize {
        let r = self.read.load(Ordering::Relaxed);
        let w = self.written.load(Ordering::Acquire);
        let n = out.len().min(w.wrapping_sub(r));
        let cap = self.capacity();
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = f32::from_bits(self.slots[(r.wrapping_add(i)) % cap].load(Ordering::Relaxed));
        }
        self.read.store(r.wrapping_add(n), Ordering::Release);
        n
    }
}

/// What the mixing thread and a device's callback share: the samples, and what the callback has to say.
pub struct Feed {
    pub ring: SampleRing,
    pub channels: usize,
    /// The device has said it's gone (its stream's error callback).
    pub lost: AtomicBool,
    /// Times the callback found too little waiting and played silence for the rest; and frames it has played.
    pub underruns: AtomicU64,
    pub played: AtomicU64,
    /// The callback counts underruns only once the mixing thread has filled the queue the first time.
    pub primed: AtomicBool,
    /// The most frames the device has asked for at once: its buffer, as it really runs.
    pub period: AtomicUsize,
}

impl Feed {
    /// A feed for `channels` channels holding up to `frames` frames.
    pub fn new(channels: usize, frames: usize) -> Feed {
        let channels = channels.max(1);
        Feed { ring: SampleRing::new(channels * frames.max(1)), channels, lost: AtomicBool::new(false), underruns: AtomicU64::new(0), played: AtomicU64::new(0), primed: AtomicBool::new(false), period: AtomicUsize::new(0) }
    }

    /// Frames waiting.
    pub fn frames(&self) -> usize {
        self.ring.len() / self.channels
    }

    /// The device's callback: fills `out` (whole frames of the feed's channels) from the queue, silence where it's
    /// short. Nothing here waits, locks or allocates.
    pub fn fill(&self, out: &mut [f32]) {
        let got = self.ring.pop(out);
        let frames = out.len() / self.channels;
        if got < out.len() {
            out[got..].fill(0.0);
            if self.primed.load(Ordering::Relaxed) {
                self.underruns.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.played.fetch_add(frames as u64, Ordering::Relaxed);
        self.period.fetch_max(frames, Ordering::Relaxed);
    }
}

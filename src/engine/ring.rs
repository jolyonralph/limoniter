//! A queue from one thread to one other, made of atomics: neither end ever waits for the other, and nothing is
//! allocated after it's made. There's one `Sender` and one `Receiver`, and each end needs `&mut` to be used, so the
//! compiler sees to it that only one thread is at each.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// What one place in the queue holds.
pub type Words = [u64; 3];

struct Ring {
    places: Box<[[AtomicU64; 3]]>,
    /// How many have ever been written, and read. Each is changed by one end only.
    written: AtomicUsize,
    read: AtomicUsize,
}

pub struct Sender(Arc<Ring>);
pub struct Receiver(Arc<Ring>);

/// A queue with room for at least `room` (rounded up to a power of two, so the counts can run over safely).
pub fn ring(room: usize) -> (Sender, Receiver) {
    let places = (0..room.max(1).next_power_of_two()).map(|_| Default::default()).collect();
    let ring = Arc::new(Ring { places, written: AtomicUsize::new(0), read: AtomicUsize::new(0) });
    (Sender(ring.clone()), Receiver(ring))
}

impl Sender {
    /// The same end again, for `live`, which sees to it that only one is used at a time.
    pub(super) fn again(&self) -> Sender {
        Sender(self.0.clone())
    }

    /// Adds to the queue, or says it's full.
    pub fn push(&mut self, words: Words) -> bool {
        let ring = &*self.0;
        let written = ring.written.load(Ordering::Relaxed);
        // Acquire: the reader has finished with the place before it's written over.
        if written.wrapping_sub(ring.read.load(Ordering::Acquire)) >= ring.places.len() {
            return false;
        }
        for (place, word) in ring.places[written & (ring.places.len() - 1)].iter().zip(words) {
            place.store(word, Ordering::Relaxed);
        }
        // Release: the words are there before the count says so.
        ring.written.store(written.wrapping_add(1), Ordering::Release);
        true
    }
}

impl Receiver {
    /// How many are waiting now. What the sender did before adding them can be seen too.
    pub fn waiting(&self) -> usize {
        self.0.written.load(Ordering::Acquire).wrapping_sub(self.0.read.load(Ordering::Relaxed))
    }

    pub fn pop(&mut self) -> Option<Words> {
        if self.waiting() == 0 {
            return None;
        }
        let ring = &*self.0;
        let read = ring.read.load(Ordering::Relaxed);
        let words = std::array::from_fn(|i| ring.places[read & (ring.places.len() - 1)][i].load(Ordering::Relaxed));
        ring.read.store(read.wrapping_add(1), Ordering::Release);
        Some(words)
    }
}

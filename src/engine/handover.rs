//! Handing something big (a song, a set of instruments) to the sound thread and getting the old one back, so the
//! window does all the making and freeing. The sound thread only ever tries: if the window has the lock at that
//! moment, it plays on with what it has and tries again at the next block. The window doesn't sleep on the lock
//! either, so the sound thread never has anyone to wake.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

struct Shared<T> {
    new: Mutex<Option<Box<T>>>,
    old: Mutex<Option<Box<T>>>,
    waiting: AtomicBool,
}

/// The window's end.
pub struct Giver<T>(Arc<Shared<T>>);
/// The sound thread's end.
pub struct Taker<T>(Arc<Shared<T>>);

pub fn handover<T>() -> (Giver<T>, Taker<T>) {
    let shared = Arc::new(Shared { new: Mutex::new(None), old: Mutex::new(None), waiting: AtomicBool::new(false) });
    // Some systems make a lock's inside when it's first used: that's now, not in the sound thread.
    drop(shared.new.lock());
    drop(shared.old.lock());
    (Giver(shared.clone()), Taker(shared))
}

fn try_lock<T>(lock: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match lock.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// For the window only: the sound thread holds a lock for a few instructions at most.
fn lock_soon<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    loop {
        if let Some(guard) = try_lock(lock) {
            return guard;
        }
        std::thread::yield_now();
    }
}

impl<T> Giver<T> {
    /// Hands one over. One given before and not taken yet is replaced.
    pub fn give(&self, thing: Box<T>) {
        self.tidy();
        {
            let mut new = lock_soon(&self.0.new);
            let replaced = new.replace(thing);
            self.0.waiting.store(true, Ordering::Release);
            // Freed with the lock let go: a big song takes a moment.
            drop(new);
            drop(replaced);
        }
        // Again, in case the last was taken in between: there must be room for the old one to come back.
        self.tidy();
    }

    /// Frees what has come back.
    pub fn tidy(&self) {
        let old = lock_soon(&self.0.old).take();
        drop(old);
    }
}

/// What came of trying.
pub enum Taken<T> {
    Nothing,
    /// There is one, but not to be had at this moment.
    NotNow,
    New(Box<T>),
}

impl<T> Taker<T> {
    pub fn any_waiting(&self) -> bool {
        self.0.waiting.load(Ordering::Acquire)
    }

    pub fn try_take(&self) -> Taken<T> {
        if !self.0.waiting.load(Ordering::Acquire) {
            return Taken::Nothing;
        }
        let Some(mut new) = try_lock(&self.0.new) else { return Taken::NotNow };
        self.0.waiting.store(false, Ordering::Relaxed);
        new.take().map_or(Taken::Nothing, Taken::New)
    }

    /// Gives an old one back to be freed, or hands it straight back if there's no room for it yet.
    pub fn try_give_back(&self, thing: Box<T>) -> Option<Box<T>> {
        match try_lock(&self.0.old) {
            Some(mut old) if old.is_none() => {
                *old = Some(thing);
                None
            }
            _ => Some(thing),
        }
    }
}

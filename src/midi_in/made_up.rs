//! A made-up driver, for the tests and for pictures: keyboards plugged in, pulled out and played by the program.

use super::{Driver, Found, Hear, Refused};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct Desk {
    plugged: Vec<Found>,
    /// Those another program has.
    taken: Vec<String>,
    /// Those open, and where what they send goes.
    open: Vec<(String, Hear)>,
    /// Whether looking for keyboards fails.
    broken: bool,
    /// Or worse, stops the thread; and how many times it has.
    panics: bool,
    panicked: u32,
}

#[derive(Clone, Default)]
pub struct MadeUp(Arc<Mutex<Desk>>);

impl MadeUp {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn plug(&self, id: &str, name: &str) {
        self.desk().plugged.push(Found { id: id.into(), name: name.into() });
    }

    #[cfg(test)]
    pub fn pull(&self, id: &str) {
        self.desk().plugged.retain(|f| f.id != id);
    }

    /// Another program takes it, or lets it go.
    pub fn take(&self, id: &str, taken: bool) {
        let mut desk = self.desk();
        desk.taken.retain(|t| t != id);
        if taken {
            desk.taken.push(id.into());
        }
    }

    #[cfg(test)]
    pub fn break_it(&self, broken: bool) {
        self.desk().broken = broken;
    }

    #[cfg(test)]
    pub fn set_panics(&self, panics: bool) {
        self.desk().panics = panics;
    }

    #[cfg(test)]
    pub fn panicked(&self) -> u32 {
        self.desk().panicked
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.desk().open.iter().any(|(open, _)| open == id)
    }

    /// The keyboard sends these, if it's open.
    pub fn send(&self, id: &str, bytes: &[u8]) {
        for (_, hear) in self.desk().open.iter_mut().filter(|(open, _)| open == id) {
            hear(bytes);
        }
    }
}

/// Open for as long as it's kept.
struct Held(MadeUp, String);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.desk().open.retain(|(id, _)| *id != self.1);
    }
}

impl Driver for MadeUp {
    fn list(&mut self) -> Result<Vec<Found>, String> {
        let mut desk = self.desk();
        if desk.panics {
            desk.panicked += 1;
            drop(desk);
            panic!("the made-up driver fell over");
        }
        if desk.broken { Err("No MIDI here".into()) } else { Ok(desk.plugged.clone()) }
    }

    fn open(&mut self, id: &str, hear: Hear) -> Result<Box<dyn std::any::Any>, Refused> {
        let mut desk = self.desk();
        if !desk.plugged.iter().any(|f| f.id == id) {
            return Err(Refused::Gone);
        }
        if desk.taken.iter().any(|t| t == id) {
            return Err(Refused::InUse);
        }
        desk.open.push((id.into(), hear));
        drop(desk);
        Ok(Box::new(Held(self.clone(), id.into())))
    }
}

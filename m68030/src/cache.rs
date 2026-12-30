//! One of the processor's two caches: 16 lines of 4 long words, each line with one tag and each long word with its
//! own valid bit.
//!
//! The tag and the valid bit are kept together as a key for each long word: the address without its lowest eight
//! bits, `VALID`, and the address space in between. So a look-up is one comparison, and a line whose long words
//! belong to two tags can't happen because `fill` empties the others.

/// Set in the key of every long word that's there.
pub const VALID: u32 = 1 << 4;
/// An empty entry's key, which no address can have.
pub const EMPTY: u32 = !0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Cache {
    pub keys: [u32; 64],
    pub data: [u32; 64],
}

impl Default for Cache {
    fn default() -> Cache {
        Cache { keys: [EMPTY; 64], data: [0; 64] }
    }
}

/// Which of the 64 long words an address goes in.
#[inline(always)]
pub fn slot(address: u32) -> usize {
    (address >> 2 & 63) as usize
}

impl Cache {
    #[inline(always)]
    pub fn get(&self, address: u32, key: u32) -> Option<u32> {
        let slot = slot(address);
        (self.keys[slot] == key).then_some(self.data[slot])
    }

    /// Puts a long word in, and empties the rest of its line if that was for another tag.
    pub fn fill(&mut self, address: u32, key: u32, data: u32) {
        let slot = slot(address);
        for other in &mut self.keys[slot & !3..=slot | 3] {
            if *other != key {
                *other = EMPTY;
            }
        }
        self.keys[slot] = key;
        self.data[slot] = data;
    }

    /// Puts a long word in and leaves its neighbours, as the 68020 does: its 64 long words each have a tag.
    pub fn fill_one(&mut self, address: u32, key: u32, data: u32) {
        self.keys[slot(address)] = key;
        self.data[slot(address)] = data;
    }

    pub fn clear(&mut self) {
        self.keys = [EMPTY; 64];
    }

    pub fn clear_entry(&mut self, address: u32) {
        self.keys[slot(address)] = EMPTY;
    }
}

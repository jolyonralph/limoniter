//! A whole machine's state as bytes, and back into one made from the same setup: its ROMs, its disks' files and what's
//! only for whoever's looking aren't in it (see `limoniter_kept`).

use limoniter_kept::Kept;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// It was kept by a program whose machine isn't made of the same parts.
    Other,
    /// It's cut short, or it's of a machine set up in another way.
    Broken,
}

pub fn keep<M: Kept>(machine: &M) -> Vec<u8> {
    let mut bytes = M::SHAPE.to_le_bytes().to_vec();
    machine.keep(&mut bytes);
    bytes
}

/// Puts a state back. If it can't be, the machine's as it was.
pub fn back<M: Kept>(machine: &mut M, bytes: &[u8]) -> Result<(), Wrong> {
    let (shape, mut rest) = bytes.split_first_chunk().ok_or(Wrong::Broken)?;
    if u64::from_le_bytes(*shape) != M::SHAPE {
        return Err(Wrong::Other);
    }
    let mut before = Vec::new();
    machine.keep(&mut before);
    // One of the same setup has as much of every memory, so it can't be longer or shorter without some of it being wrong.
    if machine.back(&mut rest).is_some() && rest.is_empty() {
        return Ok(());
    }
    machine.back(&mut &before[..]).expect("what was just kept goes back");
    Err(Wrong::Broken)
}

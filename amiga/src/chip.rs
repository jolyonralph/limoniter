//! What every chip here is: a block of logic with a clock.

/// Clocked logic. In Verilog, `out` is the assigns from the registers to the pins, and `clock` the always block.
pub trait Chip {
    type In: Copy;
    type Out: Copy;
    /// What the output pins show during this clock, from what the chip holds alone.
    fn out(&self) -> Self::Out;
    /// The end of a clock, with what the input pins had during it.
    fn clock(&mut self, pins: &Self::In);
}

/// Which set of chips: the first, the enhanced one that followed it, or AA (AGA), whose Alice is ECS's Agnus with a
/// wider bus. Each has all that the one before had. (Denise is only ever one of the first two: AA's is Lisa.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[derive(limoniter_kept::Kept)]
pub enum Set {
    Ocs,
    #[default]
    Ecs,
    Aa,
}

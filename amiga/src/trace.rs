//! A chip's pins written down a clock at a time, for a version of it in an FPGA to be played the same inputs and its
//! outputs compared. The first line names the pins with their widths in bits, inputs first, and each line after is a
//! clock, in hexadecimal: the form a Verilog test bench reads with `$readmemh` or `$fscanf`.

use crate::{agnus, denise};
use std::io::{Result, Write};

/// Pins that can be written down: their names and widths, and what they have.
pub trait Pins {
    const NAMES: &'static [(&'static str, u8)];
    fn values(&self, put: &mut dyn FnMut(u64));
}

pub struct Trace<W: Write> {
    to: W,
}

impl<W: Write> Trace<W> {
    pub fn new<I: Pins, O: Pins>(mut to: W) -> Result<Trace<W>> {
        let names = |pins: &[(&str, u8)], way: &str| pins.iter().map(|(name, bits)| format!("{way}:{name}[{bits}]")).collect::<Vec<_>>().join(" ");
        writeln!(to, "// {} {}", names(I::NAMES, "in"), names(O::NAMES, "out"))?;
        Ok(Trace { to })
    }

    pub fn clock<I: Pins, O: Pins>(&mut self, pins: &I, out: &O) -> Result<()> {
        let mut line = String::new();
        let widths = I::NAMES.iter().chain(O::NAMES).map(|(_, bits)| usize::from(bits.div_ceil(4)));
        let mut values = Vec::new();
        pins.values(&mut |value| values.push(value));
        out.values(&mut |value| values.push(value));
        for (value, digits) in values.iter().zip(widths) {
            line.push_str(&format!("{value:0digits$x} "));
        }
        writeln!(self.to, "{}", line.trim_end())
    }

    pub fn finish(self) -> W {
        self.to
    }
}

impl Pins for agnus::In {
    const NAMES: &'static [(&'static str, u8)] = &[("rga", 9), ("data", 16), ("waiting", 1), ("audio_turns", 4), ("audio_restarts", 4), ("disk_turn", 1), ("disk_writes", 1)];
    fn values(&self, put: &mut dyn FnMut(u64)) {
        put(self.rga.into());
        put(self.data.into());
        put(self.waiting.into());
        let bits = |which: fn(Option<bool>) -> bool| self.turns.audio.iter().enumerate().fold(0, |all, (n, &turn)| all | u64::from(which(turn)) << n);
        put(bits(|turn| turn.is_some()));
        put(bits(|turn| turn == Some(true)));
        put(self.turns.disk.is_some().into());
        put((self.turns.disk == Some(true)).into());
    }
}

impl Pins for agnus::Out {
    const NAMES: &'static [(&'static str, u8)] = &[("rga", 9), ("address", 21), ("read", 1), ("write", 1), ("data_out", 16), ("keep", 1), ("bus_free", 1), ("vertical_blank", 1), ("blitter_done", 1)];
    fn values(&self, put: &mut dyn FnMut(u64)) {
        put(self.rga.into());
        put(self.address.into());
        put(self.read.into());
        put(self.write.is_some().into());
        put(self.write.unwrap_or(0).into());
        put(self.keep.into());
        put((self.owner == agnus::Owner::Free).into());
        put(self.vertical_blank.into());
        put(self.blitter_done.into());
    }
}

impl Pins for denise::In {
    const NAMES: &'static [(&'static str, u8)] = &[("rga", 9), ("data", 16)];
    fn values(&self, put: &mut dyn FnMut(u64)) {
        put(self.rga.into());
        put(self.data.into());
    }
}

impl Pins for denise::Out {
    const NAMES: &'static [(&'static str, u8)] =
        &[("p0", 12), ("p1", 12), ("p2", 12), ("p3", 12), ("p4", 12), ("p5", 12), ("p6", 12), ("p7", 12)];
    fn values(&self, put: &mut dyn FnMut(u64)) {
        self.pixels.iter().for_each(|&pixel| put(pixel.into()));
    }
}

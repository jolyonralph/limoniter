#![allow(dead_code)] // a harness for more than these tests: milestone 1c uses the rest
//! A harness that runs the layer headless on Limoniter's built-in Spectrum, for the tests of this module and, in
//! milestone 1c, for the tests that the Z80 rules match the reference tick for tick: assemble a source, start a
//! 48K Spectrum at its entry from a snapshot (no tape to load), run frames with keys held down or a joystick
//! moved, and read or write the program's variables by their labels, from the assembler's own symbols.

use crate::asm::Assembly;
use crate::running::{Format, Machine, Runnable};
use crate::zx_machine::BuiltIn;
use rustzx_core::zx::keys::ZXKey;
use std::path::Path;
use std::sync::Arc;

/// The source assembled with Limoniter's own Z80 assembler.
pub(crate) fn assemble(text: &str) -> Assembly {
    crate::assemblers::assemble_own(crate::assemblers::Cpu::Z80, Path::new("gamekit.asm"), text).assembly
}

/// What went wrong in an assembly, as lines of text (empty when it's fine).
pub(crate) fn problems(assembly: &Assembly) -> Vec<String> {
    assembly.problems.iter().map(|p| format!("line {}: {}", p.line + 1, p.message)).collect()
}

/// A 48K snapshot of the program, ready to run from its entry: its bytes where they were assembled, the rest zero.
pub(crate) fn snapshot(assembly: &Assembly) -> Vec<u8> {
    let mut sna = vec![0u8; 27];
    let sp: u16 = 0xFC00 - 2;
    sna[23] = sp as u8;
    sna[24] = (sp >> 8) as u8;
    sna[25] = 1;
    let mut ram = vec![0u8; 0xC000];
    for chunk in &assembly.chunks {
        for (i, byte) in chunk.bytes.iter().enumerate() {
            let at = chunk.address as usize + i;
            if at >= 0x4000 {
                ram[at - 0x4000] = *byte;
            }
        }
    }
    let entry = assembly.start().unwrap_or(0x8000) as u16;
    ram[usize::from(sp) - 0x4000] = entry as u8;
    ram[usize::from(sp) - 0x4000 + 1] = (entry >> 8) as u8;
    sna.extend(ram);
    sna
}

/// A 128K snapshot of the program, ready to run from its entry: the same memory, banks 5, 2 and 0 in place, the others
/// zero, ROM 0 and no locking of the paging.
pub(crate) fn snapshot_128(assembly: &Assembly) -> Vec<u8> {
    let mut sna = vec![0u8; 27];
    let sp: u16 = 0xFD00;
    sna[23] = sp as u8;
    sna[24] = (sp >> 8) as u8;
    sna[25] = 1;
    let mut ram = vec![0u8; 0xC000];
    for chunk in &assembly.chunks {
        for (i, byte) in chunk.bytes.iter().enumerate() {
            let at = chunk.address as usize + i;
            if at >= 0x4000 {
                ram[at - 0x4000] = *byte;
            }
        }
    }
    sna.extend(ram);
    let entry = assembly.start().unwrap_or(0x8000) as u16;
    sna.extend(entry.to_le_bytes());
    sna.push(0); // port $7FFD: bank 0 at $C000, ROM 0
    sna.push(0); // TR-DOS not paged
    sna.extend(vec![0u8; 0x4000 * 5]); // banks 1, 3, 4, 6, 7
    sna
}

/// A program running on the built-in Spectrum.
pub(crate) struct Run {
    pub spectrum: BuiltIn,
    pub assembly: Assembly,
}

impl Run {
    /// Assembles and starts a source (silent).
    pub fn start(text: &str) -> Run {
        Self::start_with(text, false, false)
    }

    /// The same, with the beeper's samples made (to nowhere), so `loudest` can be read.
    pub fn start_heard(text: &str) -> Run {
        Self::start_with(text, true, false)
    }

    /// The game kit's Next release (a source that sets up the Next's tilemap, sprites and AY), on the built-in
    /// Spectrum with the test model of the Next's ports answering.
    pub fn start_next(text: &str) -> Run {
        Self::start_with(text, false, true)
    }

    /// A 48K as it was made: no AY, whatever the emulator would give it.
    pub fn start_48k_without_ay(text: &str) -> Run {
        Self::start_machine_with(text, false, true, false, true)
    }

    /// The same on a 128K Spectrum, with the AY's ports answering (the test model keeps what is written to them).
    pub fn start_128(text: &str) -> Run {
        Self::start_machine(text, false, true, true)
    }

    fn start_with(text: &str, heard: bool, next: bool) -> Run {
        Self::start_machine(text, heard, next, false)
    }

    fn start_machine(text: &str, heard: bool, next: bool, is_128: bool) -> Run {
        Self::start_machine_with(text, heard, next, is_128, false)
    }

    fn start_machine_with(text: &str, heard: bool, next: bool, is_128: bool, no_ay: bool) -> Run {
        let assembly = assemble(text);
        assert!(assembly.ok(), "the source doesn't assemble: {:?}", problems(&assembly));
        let run = if is_128 { Runnable { machine: Machine::Spectrum128, format: Format::Sna, name: "t.sna".into(), bytes: Arc::new(snapshot_128(&assembly)) } } else { Runnable { machine: Machine::Spectrum48, format: Format::Sna, name: "t.sna".into(), bytes: Arc::new(snapshot(&assembly)) } };
        let spectrum = if heard { BuiltIn::start_heard(&run) } else { BuiltIn::start(&run) }.expect("the Spectrum starts");
        let mut run = Run { spectrum, assembly };
        run.spectrum.ports().on = next;
        run.spectrum.ports().ay_absent = no_ay;
        run.wait_for("frame_done");
        run
    }

    /// Runs until the program first reaches a label (its start-up, which takes about 12 frames, is over).
    pub fn wait_for(&mut self, label: &str) {
        let at = self.addr(label);
        self.spectrum.set_breakpoints([at]);
        for _ in 0..200 {
            self.spectrum.frame().expect("a frame runs");
            if self.spectrum.stopped == Some(at) {
                break;
            }
        }
        assert_eq!(self.spectrum.stopped, Some(at), "{label} was reached");
        self.spectrum.set_breakpoints([]);
        self.spectrum.carry_on();
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.spectrum.frame().expect("a frame runs");
        }
    }

    /// A label's address.
    pub fn addr(&self, label: &str) -> u16 {
        *self.assembly.symbols.get(label).unwrap_or_else(|| panic!("no label {label}")) as u16
    }

    pub fn byte(&self, label: &str) -> u8 {
        self.spectrum.peek(self.addr(label))
    }

    /// The byte `offset` on from a label.
    pub fn byte_at(&self, label: &str, offset: usize) -> u8 {
        self.spectrum.peek(self.addr(label).wrapping_add(offset as u16))
    }

    pub fn word(&self, label: &str) -> u16 {
        u16::from(self.byte(label)) | u16::from(self.byte_at(label, 1)) << 8
    }

    pub fn bytes(&self, label: &str, length: usize) -> Vec<u8> {
        (0..length).map(|i| self.byte_at(label, i)).collect()
    }

    pub fn set_byte(&mut self, label: &str, value: u8) {
        let at = self.addr(label);
        self.spectrum.poke(at, &[value]);
    }

    pub fn set_bytes(&mut self, label: &str, offset: usize, values: &[u8]) {
        let at = self.addr(label).wrapping_add(offset as u16);
        self.spectrum.poke(at, values);
    }

    pub fn set_word(&mut self, label: &str, value: u16) {
        let at = self.addr(label);
        self.spectrum.poke(at, &value.to_le_bytes());
    }

    /// Sprite `n`'s entry in the table: state, x, y, frame, colour, drawn x, drawn y, the game's byte.
    pub fn sprite(&self, n: usize) -> [u8; 8] {
        let mut out = [0u8; 8];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = self.byte_at("sprites", n * 8 + i);
        }
        out
    }

    pub fn set_sprite(&mut self, n: usize, entry: [u8; 8]) {
        self.set_bytes("sprites", n * 8, &entry);
    }

    /// Moves sprite `n` and changes what it looks like, leaving its state and where it was drawn alone (the engine's
    /// bookkeeping: writing the whole entry would make it forget what's on the screen to erase).
    pub fn place(&mut self, n: usize, x: u8, y: u8, frame: u8, colour: u8) {
        self.set_bytes("sprites", n * 8 + 1, &[x, y, frame, colour]);
    }

    /// Shows or hides sprite `n`.
    pub fn show(&mut self, n: usize, shown: bool) {
        let state = self.byte_at("sprites", n * 8);
        self.set_bytes("sprites", n * 8, &[if shown { state | 1 } else { state & !1 }]);
    }

    pub fn hold(&mut self, key: ZXKey) {
        self.spectrum.key(key, true);
    }

    pub fn release(&mut self, key: ZXKey) {
        self.spectrum.key(key, false);
    }

    /// The screen's 6144 bytes of bitmap and 768 of attributes.
    pub fn screen(&self) -> Vec<u8> {
        (0x4000u16..0x5B00).map(|a| self.spectrum.peek(a)).collect()
    }

    /// The Next's ports, as the test model has them.
    pub fn ports(&mut self) -> &mut crate::zx_machine::Ports {
        self.spectrum.ports()
    }

    /// The Spectrum's RAM from $4000 to $7FFF, where the Next keeps its tilemap and the tiles' pictures.
    pub fn bank5(&self) -> Vec<u8> {
        (0x4000u16..0x8000).map(|a| self.spectrum.peek(a)).collect()
    }

    /// What the Next would show, 320 x 256 as RGBA, and what the model couldn't draw.
    pub fn next_picture(&mut self) -> (Vec<u8>, Vec<String>) {
        let memory = self.bank5();
        self.spectrum.ports().picture(&|a| memory[usize::from(a) - 0x4000])
    }

    /// The game's 24 rows of 32 letters as the Next's tilemap holds them (the letters' tiles from 128 on; anything
    /// else shows as a space).
    pub fn next_text(&self) -> Vec<String> {
        let memory = self.bank5();
        (0..24)
            .map(|row| {
                (0..32)
                    .map(|col| {
                        let at = ((row + 2) * 40 + col + 4) * 2;
                        let tile = memory[at];
                        if tile >= 128 { char::from(tile - 128 + 32) } else { ' ' }
                    })
                    .collect()
            })
            .collect()
    }

    /// The T-states into a frame at which an address was last reached, over `frames` frames (the last one counts).
    pub fn reached(&mut self, label: &str, frames: usize) -> Option<usize> {
        let at = self.addr(label);
        self.spectrum.time(at);
        self.frames(frames);
        self.spectrum.reached()
    }
}

/// A bare Z80 with 64K (no contention, no hardware) and the program in it, for timing routines one at a time.
pub(crate) fn bare(assembly: &Assembly) -> crate::sfx::z80::Machine {
    let image = assembly.image(0x8000, assembly.highest().unwrap_or(0x8000));
    crate::sfx::z80::Machine::with(&image, 0x8000)
}

/// Calls a routine on a bare Z80 (registers as the caller left them) and says how many T-states it took, up to and
/// including its RET.
pub(crate) fn call(machine: &mut crate::sfx::z80::Machine, assembly: &Assembly, label: &str) -> u64 {
    let address = *assembly.symbols.get(label).unwrap_or_else(|| panic!("no label {label}")) as u16;
    let sp = 0xFF00u16 - 2;
    machine.cpu.regs.set_sp(sp);
    machine.bus.memory[usize::from(sp)] = 0;
    machine.bus.memory[usize::from(sp) + 1] = 0;
    machine.cpu.regs.set_pc(address);
    let start = machine.bus.t;
    for _ in 0..20_000_000 {
        if machine.cpu.regs.get_pc() == 0 {
            return machine.bus.t - start;
        }
        machine.cpu.emulate(&mut machine.bus);
    }
    panic!("{label} didn't return");
}

rustzx-core 0.16.0 from crates.io (https://github.com/rustzx/rustzx), MIT licence (LICENSE.md).

Changes, for Limoniter's debugger: `DebugInterface::check_memory_write`, called from
`ZXController::write_internal`, which can stop emulation after an instruction writes to memory.

And `DebugInterface::blocks_memory_write`, which makes `write_internal` leave memory as it is (the trainer's
Block writes), and `DebugInterface::port_write`, called with every port write (the debug console port).

And `Emulator::z80_registers`, reading the registers without saving a snapshot, for breakpoint conditions.

And `DebugInterface::instruction_done`, called after each instruction with the frame's clock, for the profiler.

- `emulator/fastload/tap.rs`: the fast tape load always checks a block's first byte as its flag, rather than only
  when the Z flag is clear, as Fuse's trap does: the Sinclair ROM always enters LD-BYTES with Z clear, but OpticOS
  (a replacement ROM Limoniter runs) doesn't, and its LOAD then never matched a block.

- `zx::roms` is public, so the screen designer can write text in the 48K ROM's own font (at $3D00).

- `TapeImpl::blocks_begun` and `is_running`, and `Emulator::tape_progress`, so the tape browser can highlight the
  block being loaded, played or taken by a fast load.

- Tapes on the 128K and each file's loading progress (0.23):
  - `TapeImpl::position` (`TapePosition`) and `Emulator::tape_position`: the block, the T-states played into it,
    the bytes read and whether a fast load took it, for the tape browser's progress bars.
  - A fast load (the trap at LD-BREAK) also works while the tape is playing, between blocks or in a block's pilot
    tone (`can_fast_load`, `TapeImpl::take_block`): the ROM's loads are taken at once, the tape carries on after
    the block taken (with the usual second's pause), and a custom loader still hears it play. Before, a playing
    tape always loaded at the real speed, and only a stopped one fast. `fastload/tap.rs` calls `take_block`.
  - The tape starts with a quarter of a second's quiet (`LEADING_QUIET`), so the autoload snapshot's loader, already
    waiting in LD-BYTES, comes back round to LD-BREAK and the first block is taken at once too.
  - A tape that has played to its end stays there, rather than rewinding, so where it got to still shows.
  - Loading at the real speed (fast loading off), the tape's signal is heard through the beeper while it plays
    (`ZXController::tape_heard`, `ZXBeeper::hear_tape`, set in `ZXController::wait_internal`), quieter than the
    beeper, as on the real machine.
  - A 48K SNA snapshot loaded on a 128K goes into banks 5, 2 and 0 with 0x7FFD = 0x10 (the 48K ROM, paging
    unlocked: USR 0 mode); before, it went into banks 0, 1 and 2. `Emulator::autoload_usr0` loads the 48K autoload
    snapshot that way, typing LOAD "" in USR 0 mode.

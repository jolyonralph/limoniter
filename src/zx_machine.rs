//! The ZX Spectrum built into Limoniter: a 48K or 128K, emulated by rustzx-core, running a program in a panel
//! beside the file it came from. It loads tapes (TAP, and TZX made into TAP) and snapshots (SNA, and Z80 made
//! into SNA); the Spectrum ROMs come with rustzx, as Amstrad allows for emulators.

use crate::running::{Format, Machine, Runnable};
use rustzx_core::host::{BufferCursor, FrameBuffer, FrameBufferSource, Host, HostContext, Snapshot, SnapshotRecorder, Stopwatch, Tape};
use rustzx_core::zx::keys::{CompoundKey, ZXKey};
use rustzx_core::zx::machine::ZXMachine;
use rustzx_core::zx::video::colors::{ZXBrightness, ZXColor};
use rustzx_core::{EmulationMode, Emulator, RustzxSettings};
use std::time::{Duration, Instant};

/// The whole picture, border and all.
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
/// Where the screen sits inside the border.
const SCREEN_LEFT: usize = 32;
const SCREEN_TOP: usize = 24;
const FRAMES_PER_SECOND: f64 = 50.08;

/// The ports beyond the Spectrum's own: none, except in the tests, where the game kit's Next release runs on a model of
/// the Next's (switched on by the harness; off, it takes no port).
#[cfg(not(test))]
type Ports = rustzx_core::host::StubIoExtender;
#[cfg(test)]
pub(crate) type Ports = crate::gamekit_next::model::Ports;

struct LimoniterHost;

impl Host for LimoniterHost {
    type Context = Context;
    type TapeAsset = BufferCursor<Vec<u8>>;
    type FrameBuffer = Pixels;
    type EmulationStopwatch = Watch;
    type IoExtender = Ports;
    type DebugInterface = Breaks;
}

/// Where the program is to stop: its breakpoints, after one instruction when stepping, or at the instruction after
/// a CALL being stepped over.
#[derive(Default)]
pub struct Breaks {
    at: std::collections::HashSet<u16>,
    step: bool,
    once: Option<u16>,
    /// The places watched, and the accesses to them since it last looked, each with the byte read or written. The
    /// program stops once the instruction doing it is over, and the machine judges them (see `watchpoints`).
    watched: Vec<(u16, u16, crate::watchpoints::Access)>,
    touched: Vec<(crate::watchpoints::Access, u16, u8)>,
    /// Where the instruction now running began, where the one that touched a watched place began, and how many
    /// have run since the last stop.
    began: u16,
    touched_by: u16,
    instructions: u64,
    /// Addresses whose writes are stopped (the trainer's Block writes), and what the program wrote to the debug
    /// console port.
    blocked: std::collections::HashSet<u16>,
    console: crate::debug_console::Console,
    /// Whether the last stop was at a breakpoint, rather than a step's end.
    at_breakpoint: bool,
    /// While profiling: T-states and times run at each address, and the instruction running and when it began.
    profile: Option<Box<Profile>>,
    /// Where the ROM starts each BASIC statement, while a BASIC program is being debugged; and whether that's
    /// what it stopped at.
    basic_at: std::collections::HashSet<u16>,
    at_basic: bool,
    /// For the tests: an address, and the T-states into the frame when it was last reached.
    #[cfg(test)]
    pub timed: Option<(u16, Option<usize>)>,
}

impl rustzx_core::host::DebugInterface for Breaks {
    fn check_pc_breakpoint(&mut self, address: u16) -> bool {
        self.began = address;
        self.instructions += 1;
        self.at_breakpoint = false;
        self.at_basic = self.basic_at.contains(&address);
        if self.at_basic {
            return true;
        }
        if self.step {
            self.step = false;
            return true;
        }
        if self.once == Some(address) {
            self.once = None;
            return true;
        }
        self.at_breakpoint = self.at.contains(&address);
        self.at_breakpoint
    }

    fn instruction_done(&mut self, next: u16, clock: usize, frame: usize) {
        #[cfg(test)]
        if let Some((address, when)) = self.timed.as_mut()
            && *address == next
        {
            *when = Some(clock);
        }
        let Some(profile) = self.profile.as_mut().filter(|p| p.counting) else {
            return;
        };
        if let Some((pc, began)) = profile.running {
            // The frame's clock starts again each frame.
            let spent = if clock >= began { clock - began } else { clock + frame - began };
            profile.t_states[usize::from(pc)] += spent as u64;
            profile.runs[usize::from(pc)] += 1;
        }
        profile.running = Some((next, clock));
    }

    fn blocks_memory_write(&mut self, address: u16) -> bool {
        !self.blocked.is_empty() && self.blocked.contains(&address)
    }

    fn port_write(&mut self, port: u16, value: u8) {
        if port & 0xFF == u16::from(crate::debug_console::Z80_PORT) {
            self.console.put(value);
        }
    }

    fn check_memory_write(&mut self, address: u16, value: u8) -> bool {
        self.touch(crate::watchpoints::Access::Write, address, value)
    }

    fn check_memory_read(&mut self, address: u16, value: u8) -> bool {
        self.touch(crate::watchpoints::Access::Read, address, value)
    }
}

impl Breaks {
    /// Notes an access to a watched place, so the instruction can be stopped after.
    fn touch(&mut self, what: crate::watchpoints::Access, address: u16, value: u8) -> bool {
        if self.watched.iter().any(|(from, to, access)| access.covers(what) && (*from..=*to).contains(&address)) {
            if self.touched.is_empty() {
                self.touched_by = self.began;
            }
            if self.touched.len() < 64 {
                self.touched.push((what, address, value));
            }
            return true;
        }
        false
    }
}

/// What the debugger keeps beside the emulator: the watchpoints' judge, the breakpoints' hit rules, and counts.
#[derive(Default)]
struct DebugState {
    watcher: crate::watchpoints::Watcher,
    hit_rules: std::collections::BTreeMap<u16, crate::watchpoints::HitRule>,
    hit_counts: std::collections::BTreeMap<u16, u64>,
    frames: u64,
    /// How many tape blocks had been begun at the last frame, and the frame the count last changed on.
    tape_moved: (usize, u64),
}

/// Where the tape has got to, for the tape browser's highlight and its progress bars.
#[derive(Clone, Debug, PartialEq)]
pub struct TapeSpot {
    /// The data block being loaded, or the last one that was, counting from 0 as the tape's own blocks do.
    pub block: usize,
    /// Whether the tape is still going, rather than stopped or finished.
    pub loading: bool,
    /// How far through that block the tape is, from 0 to 1: by the time its pulses take that have been played, or
    /// all of it once a fast load has taken it.
    pub through: f32,
    /// How long each of the tape's blocks takes to play, in T-states, to weigh a file's blocks against each other.
    pub lengths: std::sync::Arc<[u64]>,
}

impl TapeSpot {
    /// How much of a file on the tape (its blocks `first` to `last`) has been loaded, from 0 to 1: none before the
    /// tape gets to it, all once it's past, and in between by how long each block takes to play.
    pub fn file_progress(&self, first: usize, last: usize) -> f32 {
        if self.block < first {
            return 0.0;
        }
        if self.block > last {
            return 1.0;
        }
        let length = |block: usize| self.lengths.get(block).copied().unwrap_or(1).max(1) as f64;
        let whole: f64 = (first..=last).map(length).sum();
        let done: f64 = (first..self.block).map(length).sum::<f64>() + f64::from(self.through) * length(self.block);
        (done / whole).clamp(0.0, 1.0) as f32
    }
}

/// How the built-in Spectrum starts a tape: on the 128K in USR 0 mode (the 48K's BASIC, with paging unlocked), and
/// at the real speed (every block played, with its stripes and sound) rather than the ROM's loads taken at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapeStart {
    pub usr0: bool,
    pub real_speed: bool,
}

/// How long each block of a TAP tape takes the built-in Spectrum to play, in T-states, as rustzx plays it with the
/// ROM's timings: a pilot tone of 2168-T-state pulses (8063 before a header, 3223 before data), the two sync pulses,
/// and each bit as two pulses of 855 (a 0) or 1710 (a 1). The pause after each isn't counted: the block is loaded
/// when its last bit is.
pub fn block_lengths(tap: &[u8]) -> Vec<u64> {
    crate::basic::tape_blocks(tap)
        .0
        .iter()
        .map(|block| {
            let pilot: u64 = if block.first() == Some(&0) { 8063 } else { 3223 };
            let ones: u64 = block.iter().map(|b| u64::from(b.count_ones())).sum();
            let bits = block.len() as u64 * 8;
            pilot * 2168 + 667 + 735 + (bits - ones) * 2 * 855 + ones * 2 * 1710
        })
        .collect()
}

/// What the profiler has counted: T-states spent at each address and how many times each ran.
pub struct Profile {
    pub t_states: Vec<u64>,
    pub runs: Vec<u64>,
    running: Option<(u16, usize)>,
    /// Whether it's still counting; once stopped, what was counted is kept to read.
    counting: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Profile { t_states: vec![0; 65536], runs: vec![0; 65536], running: None, counting: true }
    }
}

/// The Z80's registers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registers {
    pub af: u16,
    pub bc: u16,
    pub de: u16,
    pub hl: u16,
    pub ix: u16,
    pub iy: u16,
    pub sp: u16,
    pub pc: u16,
    pub af2: u16,
    pub bc2: u16,
    pub de2: u16,
    pub hl2: u16,
    pub i: u8,
    pub r: u8,
    pub iff: bool,
    pub im: u8,
}

/// A snapshot written into memory.
struct Recording<'a>(&'a mut Vec<u8>);

impl rustzx_core::host::DataRecorder for Recording<'_> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, rustzx_core::error::IoError> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
}

#[derive(Clone)]
struct Context;

impl HostContext<LimoniterHost> for Context {
    fn frame_buffer_context(&self) {}
}

/// A picture the emulator draws into, as red, green, blue and alpha.
struct Pixels {
    width: usize,
    rgba: Vec<u8>,
}

/// The Spectrum's colours, normal and bright, as most emulators show them.
fn colour(colour: ZXColor, brightness: ZXBrightness) -> [u8; 4] {
    let level = if matches!(brightness, ZXBrightness::Bright) { 0xFF } else { 0xD7 };
    let bits = colour as u8;
    let on = |bit: u8| if bits & bit != 0 { level } else { 0 };
    [on(2), on(4), on(1), 0xFF]
}

impl FrameBuffer for Pixels {
    type Context = ();

    fn new(width: usize, height: usize, _source: FrameBufferSource, _context: ()) -> Self {
        Pixels { width, rgba: vec![0; width * height * 4] }
    }

    fn set_color(&mut self, x: usize, y: usize, colour_now: ZXColor, brightness: ZXBrightness) {
        let at = (y * self.width + x) * 4;
        if let Some(pixel) = self.rgba.get_mut(at..at + 4) {
            pixel.copy_from_slice(&colour(colour_now, brightness));
        }
    }
}

struct Watch(Instant);

impl Stopwatch for Watch {
    fn new() -> Self {
        Watch(Instant::now())
    }

    fn measure(&self) -> Duration {
        self.0.elapsed()
    }
}

/// A key held down for a few frames and then let go, for a character typed.
/// Keys clicked on the drawn keyboard: held while the mouse button is, and for a few frames at least, so the ROM
/// sees even a quick click.
struct BoardPress {
    keys: Vec<ZXKey>,
    frames: u32,
    let_go: bool,
}

/// The same key, as ZXKey has no `==`.
fn same(a: ZXKey, b: ZXKey) -> bool {
    std::mem::discriminant(&a) == std::mem::discriminant(&b)
}

struct Tap {
    keys: Vec<ZXKey>,
    frames: u32,
}

/// The built-in Spectrum, running.
pub struct BuiltIn {
    emulator: Emulator<LimoniterHost>,
    /// When frames were last caught up to, and how many are owed since.
    last: Instant,
    owed: f64,
    pub paused: bool,
    /// Where the program stopped, at a breakpoint or a step: the address of the instruction to run next.
    pub stopped: Option<u16>,
    /// Why, when it's more than a breakpoint: a write it was watching for, or a condition it couldn't work out.
    pub stop_reason: Option<String>,
    /// What each conditional breakpoint must be true to stop, with the labels they may name.
    conditions: std::collections::BTreeMap<u16, String>,
    /// Watchpoints, hit counts and the counts shown while debugging.
    debug: DebugState,
    labels: Option<std::sync::Arc<std::collections::BTreeMap<String, i64>>>,
    /// Memory as it was at the last stop, for what's changed since to stand out.
    pub memory_before: Option<std::sync::Arc<Vec<u8>>>,
    /// Whether it's a 128K, whose own BASIC runs from another ROM.
    machine_128: bool,
    /// Whether it runs OpticOS's ROM, which takes keywords letter by letter and has its own keys.
    opticos: bool,
    /// Debugging a BASIC program: the lines to stop at, whether to stop at the next statement, and where it
    /// stopped, as a line and statement.
    basic_lines: Option<std::collections::BTreeSet<u16>>,
    basic_step: bool,
    pub basic_stopped: Option<(u16, u8)>,
    /// The line and statement last passed, so a line's breakpoint stops once as it starts.
    basic_last: Option<(u16, u8)>,
    /// The line a BASIC program loaded from tape is about to start at, until it runs on: a breakpoint set on it
    /// then still stops there.
    first_statement: Option<u16>,
    taps: std::collections::VecDeque<Tap>,
    held: Vec<ZXKey>,
    /// Keys held down on the keyboard drawn under the screen, apart from those held on the computer's own.
    board: Option<BoardPress>,
    /// Caps Shift and Symbol Shift clicked on that keyboard, waiting to go with the next key clicked.
    pub caps_latched: bool,
    pub symbol_latched: bool,
    /// The picture, made afresh each frame.
    picture: Vec<u8>,
    /// Where its sound goes, if anywhere, and whether it's muted.
    speaker: Option<crate::speaker::Speaker>,
    pub muted: bool,
    /// How loud the loudest sound made has been, for the tests.
    #[cfg(test)]
    loudest: f32,
    /// How its tape was started, and how long each of the tape's blocks takes to play.
    start: TapeStart,
    tape_lengths: std::sync::Arc<[u64]>,
}

/// The OpticOS ROM as a file, for an emulator to be given: written once into Limoniter's temporary folder.
pub fn opticos_rom_file() -> std::path::PathBuf {
    let rom = crate::opticos_rom::current();
    let path = std::env::temp_dir().join("limoniter").join(format!("opticos-{}.rom", rom.version));
    if std::fs::read(&path).ok().as_deref() != Some(rom.bytes) {
        let _ = std::fs::create_dir_all(path.parent().expect("in a folder"));
        let _ = std::fs::write(&path, rom.bytes);
    }
    path
}

/// A ROM from memory, as rustzx loads one.
struct RomBytes(Option<&'static [u8]>);

impl rustzx_core::host::RomSet for RomBytes {
    type Asset = BufferCursor<&'static [u8]>;

    fn format(&self) -> rustzx_core::host::RomFormat {
        rustzx_core::host::RomFormat::Binary16KPages
    }

    fn next_asset(&mut self) -> Option<Self::Asset> {
        self.0.take().map(BufferCursor::new)
    }
}

/// The frames to give OpticOS from switching on before typing: its chime is 1.2 seconds, and keys pressed during
/// it, or just after, are lost.
const OPTICOS_BOOT_FRAMES: usize = 200;

impl BuiltIn {
    /// Whether it can run this; if not, what it can't do.
    pub fn takes(run: &Runnable) -> Result<(), &'static str> {
        if !matches!(run.machine, Machine::Spectrum48 | Machine::Spectrum128 | Machine::OpticOs) {
            return Err("is a 48K and 128K; this is for another machine.");
        }
        match run.format {
            Format::Tap | Format::Tzx | Format::Sna | Format::Z80 => Ok(()),
            _ => Err("runs tapes and snapshots (.tap, .tzx, .sna, .z80)."),
        }
    }

    /// Starts a Spectrum running a program, silently.
    #[cfg(test)]
    pub fn start(run: &Runnable) -> Result<BuiltIn, String> {
        Self::start_inner(run, None, None, TapeStart::default())
    }

    /// Starts a Spectrum running a program, making its sound (to go nowhere), so that `loudest` can be read.
    #[cfg(test)]
    pub fn start_heard(run: &Runnable) -> Result<BuiltIn, String> {
        Self::start_inner(run, Some(44100), None, TapeStart::default())
    }

    /// How loud the loudest sound it's made has been, from 0 to 1.
    #[cfg(test)]
    pub fn loudest(&self) -> f32 {
        self.loudest
    }

    /// Starts a Spectrum running a program, its sound going to a speaker if one's given.
    pub fn start_with(run: &Runnable, speaker: Option<crate::speaker::Speaker>) -> Result<BuiltIn, String> {
        Self::start_tape(run, speaker, TapeStart::default())
    }

    /// The same, with a tape started as `start` says: in USR 0 mode on the 128K, and at the real speed.
    pub fn start_tape(run: &Runnable, speaker: Option<crate::speaker::Speaker>, start: TapeStart) -> Result<BuiltIn, String> {
        let rate = speaker.as_ref().map(|s| s.rate);
        Self::start_inner(run, rate, speaker, start)
    }

    /// Starts it silently, with its tape started as `start` says.
    #[cfg(test)]
    pub fn start_as(run: &Runnable, start: TapeStart) -> Result<BuiltIn, String> {
        Self::start_inner(run, None, None, start)
    }

    /// Starts it, making sound at `rate` if there's a rate, to go to the speaker if there's one.
    fn start_inner(run: &Runnable, rate: Option<u32>, speaker: Option<crate::speaker::Speaker>, start: TapeStart) -> Result<BuiltIn, String> {
        Self::takes(run).map_err(|why| crate::i18n::tf!("The built-in Spectrum {why}"))?;
        // A snapshot says which Spectrum it's from; a tape loads on a 128K only if it says so.
        let (machine, snapshot) = match run.format {
            Format::Sna => (if run.bytes.len() == 49179 { Machine::Spectrum48 } else { Machine::Spectrum128 }, Some(run.bytes.to_vec())),
            Format::Z80 => {
                let sna = z80_to_sna(&run.bytes)?;
                (if sna.len() == 49179 { Machine::Spectrum48 } else { Machine::Spectrum128 }, Some(sna))
            }
            _ => (run.machine, None),
        };
        // USR 0 mode is a way of loading a tape on the 128K: LOAD "" typed in its 48K BASIC.
        let usr0 = start.usr0 && machine == Machine::Spectrum128 && snapshot.is_none();
        let start = TapeStart { usr0, ..start };
        let settings = RustzxSettings {
            machine: if machine == Machine::Spectrum128 { ZXMachine::Sinclair128K } else { ZXMachine::Sinclair48K },
            emulation_mode: EmulationMode::FrameCount(1),
            // The ROM's own tape loads are taken at once, unless the tape's to go at the real speed; a custom
            // loader has the tape played to it either way. OpticOS's LOAD is always given its blocks at once.
            tape_fastload_enabled: !start.real_speed || machine == Machine::OpticOs,
            // A Kempston joystick, for the keys given to it (see `control_hints`); a game that doesn't look for one
            // reads its port as it always would.
            kempston_enabled: true,
            mouse_enabled: false,
            // OpticOS has its own ROM, and its own LOAD "" typed, as the autoload snapshot is the Sinclair ROM's.
            load_default_rom: machine != Machine::OpticOs,
            autoload_enabled: machine != Machine::OpticOs && !usr0,
            // The beeper, and the 128K's AY chip in stereo, at the speaker's own rate.
            ay_mode: rustzx_core::zx::sound::ay::ZXAYMode::ABC,
            ay_enabled: true,
            beeper_enabled: true,
            sound_enabled: rate.is_some(),
            sound_volume: 100,
            sound_sample_rate: rate.unwrap_or(44100) as usize,
        };
        let mut emulator = Emulator::<LimoniterHost>::new(settings, Context).map_err(|e| crate::i18n::tf!("The built-in Spectrum couldn't start: {e:?}"))?;
        emulator.set_debug_interface(Breaks::default());
        #[cfg(test)]
        emulator.set_io_extender(Ports::default());
        if machine == Machine::OpticOs {
            emulator.load_rom(RomBytes(Some(crate::opticos_rom::current().bytes))).map_err(|e| crate::i18n::tf!("The OpticOS ROM couldn't be loaded: {e:?}"))?;
            return Self::start_opticos(emulator, run, snapshot, speaker);
        }
        match snapshot {
            Some(sna) => emulator.load_snapshot(Snapshot::Sna(BufferCursor::new(sna))).map_err(|e| crate::i18n::tf!("The snapshot couldn't be loaded: {e:?}"))?,
            None => {
                let tap = if run.format == Format::Tzx { tzx_to_tap(&run.bytes)? } else { run.bytes.to_vec() };
                let basic_first = tap.get(2..4) == Some(&[0, 0][..]);
                let tape_lengths = block_lengths(&tap).into();
                emulator.load_tape(Tape::Tap(BufferCursor::new(tap))).map_err(|e| crate::i18n::tf!("The tape couldn't be loaded: {e:?}"))?;
                if usr0 {
                    emulator.autoload_usr0().map_err(|e| crate::i18n::tf!("The tape couldn't be loaded: {e:?}"))?;
                }
                emulator.play_tape();
                // In USR 0 mode the 128K runs the 48K's BASIC, whose statements the BASIC debugger knows as a 48K's.
                let mut built = BuiltIn { emulator, last: Instant::now(), owed: 0.0, paused: false, taps: Default::default(), held: Vec::new(), stopped: None, stop_reason: None, machine_128: machine == Machine::Spectrum128 && !usr0, opticos: false, conditions: Default::default(), debug: Default::default(), labels: None, memory_before: None, basic_lines: None, basic_step: false, basic_stopped: None, basic_last: None, first_statement: None, board: None, caps_latched: false, symbol_latched: false, picture: vec![0; WIDTH * HEIGHT * 4], speaker: None, muted: false, #[cfg(test)] loudest: 0.0, start, tape_lengths };
                // A tape that starts with a BASIC program loads that much at once: it's loaded when the program
                // starts running, and PPC, the line being run, is a line at last. Not at the real speed, which
                // shows the whole tape loading as the machine would.
                if basic_first && !start.real_speed {
                    // Loading at once makes no sound worth hearing. It stops just before the program's first
                    // statement, so a breakpoint on its first line can still be seen.
                    built.set_basic_breakpoints(Some(Default::default()));
                    built.basic_step = true;
                    for _ in 0..50 * 90 {
                        built.frame()?;
                        if built.basic_stopped.is_some() {
                            break;
                        }
                    }
                    built.first_statement = built.basic_stopped.take().map(|(line, _)| line);
                    built.basic_step = false;
                    built.paused = false;
                    built.stopped = None;
                    built.set_basic_breakpoints(None);
                }
                built.speaker = speaker;
                return Ok(built);
            }
        }
        Ok(BuiltIn { emulator, last: Instant::now(), owed: 0.0, paused: false, taps: Default::default(), held: Vec::new(), stopped: None, stop_reason: None, machine_128: machine == Machine::Spectrum128, opticos: false, conditions: Default::default(), debug: Default::default(), labels: None, memory_before: None, basic_lines: None, basic_step: false, basic_stopped: None, basic_last: None, first_statement: None, board: None, caps_latched: false, symbol_latched: false, picture: vec![0; WIDTH * HEIGHT * 4], speaker, muted: false, #[cfg(test)] loudest: 0.0, start, tape_lengths: std::sync::Arc::from([]) })
    }

    /// OpticOS started, with the program's tape in: it boots (playing its chime), and LOAD "" is typed for it, then
    /// RUN for an OpticBASIC program that doesn't start itself.
    fn start_opticos(mut emulator: Emulator<LimoniterHost>, run: &Runnable, snapshot: Option<Vec<u8>>, speaker: Option<crate::speaker::Speaker>) -> Result<BuiltIn, String> {
        if snapshot.is_some() {
            return Err(crate::i18n::tr("OpticOS runs tapes; a snapshot holds its own ROM's state.").into());
        }
        let tap = if run.format == Format::Tzx { tzx_to_tap(&run.bytes)? } else { run.bytes.to_vec() };
        // An OpticBASIC program whose header names no PROC to start is RUN once it's loaded.
        let blocks = crate::basic::tape_blocks(&tap).0;
        let needs_run = blocks.len() >= 2 && blocks[0].len() >= 18 && blocks[0][1] == 0 && u16::from_le_bytes([blocks[0][14], blocks[0][15]]) >= 0x8000 && blocks[1].get(1..5) == Some(&crate::opticbasic::SIGNATURE[..]);
        let tape_lengths = block_lengths(&tap).into();
        // The tape is left stopped: OpticOS keeps the tape routines where emulators catch them, so its LOAD is
        // given each block at once.
        emulator.load_tape(Tape::Tap(BufferCursor::new(tap))).map_err(|e| crate::i18n::tf!("The tape couldn't be loaded: {e:?}"))?;
        let mut built = BuiltIn { emulator, last: Instant::now(), owed: 0.0, paused: false, taps: Default::default(), held: Vec::new(), stopped: None, stop_reason: None, machine_128: false, opticos: true, conditions: Default::default(), debug: Default::default(), labels: None, memory_before: None, basic_lines: None, basic_step: false, basic_stopped: None, basic_last: None, first_statement: None, board: None, caps_latched: false, symbol_latched: false, picture: vec![0; WIDTH * HEIGHT * 4], speaker: None, muted: false, #[cfg(test)] loudest: 0.0, start: TapeStart::default(), tape_lengths };
        // Past the boot chime to the prompt, at once.
        for _ in 0..OPTICOS_BOOT_FRAMES {
            built.frame()?;
        }
        for c in "LOAD \"\"\n".chars() {
            built.type_char(c);
        }
        if needs_run {
            for c in "RUN\n".chars() {
                built.type_char(c);
            }
        }
        built.speaker = speaker;
        Ok(built)
    }

    /// The model of the Next's ports the tests run a program on.
    #[cfg(test)]
    pub(crate) fn ports(&mut self) -> &mut Ports {
        self.emulator.io_extender().expect("the test Spectrum has its ports")
    }

    /// Runs the frames due since last time: at the Spectrum's own speed, catching up at most a few frames, so a
    /// window that wasn't drawn for a while doesn't race ahead.
    pub fn catch_up(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self.paused {
            self.last = now;
            if let Some(speaker) = &self.speaker {
                speaker.clear();
            }
            return Ok(());
        }
        self.owed = (self.owed + now.duration_since(self.last).as_secs_f64() * FRAMES_PER_SECOND).min(5.0);
        self.last = now;
        while self.owed >= 1.0 && !self.paused {
            self.owed -= 1.0;
            self.frame()?;
        }
        Ok(())
    }

    /// The block of the tape being loaded, or the last one that was, once the tape has begun. A tape the machine
    /// stopped to load from at once (OpticOS's way) counts as loading while its blocks keep coming, which is
    /// taken to be the last three seconds.
    pub fn tape_spot(&self) -> Option<TapeSpot> {
        let at = self.emulator.tape_position();
        let block = at.blocks_begun.checked_sub(1)?;
        let moved = if at.blocks_begun == self.debug.tape_moved.0 { self.debug.tape_moved.1 } else { self.debug.frames };
        // Played, it's as far through as the time its pulses take; taken by a fast load, it's all there at once.
        let through = match self.tape_lengths.get(block) {
            _ if at.fast_loaded => 1.0,
            Some(length) => (at.clocks as f64 / (*length).max(1) as f64).min(1.0) as f32,
            None => 0.0,
        };
        Some(TapeSpot { block, loading: at.running || self.debug.frames.saturating_sub(moved) < 150, through, lengths: self.tape_lengths.clone() })
    }

    /// How its tape was started: in USR 0 mode, and at the real speed.
    pub fn tape_start(&self) -> TapeStart {
        self.start
    }

    /// Loads the tape at the real speed from now on, or takes the ROM's loads at once.
    pub fn set_real_speed(&mut self, on: bool) {
        // OpticOS's tape stays stopped, its blocks given to its LOAD at once.
        if self.opticos {
            return;
        }
        self.start.real_speed = on;
        self.emulator.set_fast_load(!on);
    }

    /// Runs one frame.
    pub fn frame(&mut self) -> Result<(), String> {
        self.debug.frames += 1;
        let (begun, _) = self.emulator.tape_progress();
        if begun != self.debug.tape_moved.0 {
            self.debug.tape_moved = (begun, self.debug.frames);
        }
        self.first_statement = None;
        self.press_taps();
        self.board_tick();
        // A breakpoint whose condition isn't true is passed straight on; enough of them in a frame and it stops
        // anyway, so a mistake can't hold the window up.
        for _ in 0..20_000 {
            let info = self.emulator.emulate_frames(Duration::from_millis(500)).map_err(|e| crate::i18n::tf!("The built-in Spectrum stopped: {e:?}"))?;
            if !matches!(info.stop_reason, rustzx_core::EmulationStopReason::Breakpoint) {
                break;
            }
            let (touched, at_breakpoint, at_basic, began) = self.emulator.debug_interface().map_or((Vec::new(), false, false, 0), |b| (std::mem::take(&mut b.touched), b.at_breakpoint, b.at_basic, b.touched_by));
            let registers = self.quick_registers();
            if at_basic && touched.is_empty() {
                // A BASIC statement is about to run: stop if stepping, or at the start of a line with a breakpoint.
                let paged_right = match registers.pc {
                    crate::zx_basic_debug::STATEMENT_48 => !self.is_128() || self.peek(23388) & 0x10 != 0,
                    _ => self.is_128() && self.peek(23388) & 0x10 == 0,
                };
                if !paged_right {
                    continue;
                }
                let here = (u16::from_le_bytes([self.peek(crate::zx_basic_debug::PPC), self.peek(crate::zx_basic_debug::PPC + 1)]), self.peek(crate::zx_basic_debug::SUBPPC));
                let new_line = self.basic_last.is_none_or(|(line, _)| line != here.0);
                self.basic_last = Some(here);
                let at_line = new_line && self.basic_lines.as_ref().is_some_and(|lines| lines.contains(&here.0));
                if !(self.basic_step || at_line) || here.0 > 9999 {
                    continue;
                }
                self.basic_step = false;
                self.basic_stopped = Some(here);
                self.stop_reason = None;
                self.paused = true;
                self.stopped = Some(registers.pc);
                break;
            }
            if !touched.is_empty() {
                // Something watched was read or written: the rules decide whether it stops.
                let emulator = &self.emulator;
                let peek = |a: u32| emulator.peek(a as u16);
                let hit = touched.iter().find_map(|(access, address, value)| self.debug.watcher.judge(*access, u32::from(*address), *value, &peek));
                match hit {
                    Some(hit) => self.stop_reason = Some(hit.reason(Some(u32::from(began)), 4)),
                    None => continue,
                }
            } else if at_breakpoint {
                self.stop_reason = None;
                if let Some(condition) = self.conditions.get(&registers.pc) {
                    let emulator = &self.emulator;
                    let peek = |a: u16| emulator.peek(a);
                    let seen = crate::debug_panel::Seen { registers: Some(&registers), peek: &peek, labels: self.labels.as_deref() };
                    match crate::debug_panel::eval(condition, &seen) {
                        Ok(0) => continue,
                        Ok(_) => self.stop_reason = Some(crate::i18n::tf!("Stopped because {condition}")),
                        Err(problem) => self.stop_reason = Some(crate::i18n::tf!("The condition {condition} couldn't be worked out: {problem}")),
                    }
                }
                // Reached with its condition true: counted, and the hit rule says whether to stop.
                if let Some(rule) = self.debug.hit_rules.get(&registers.pc).copied() {
                    let count = self.debug.hit_counts.entry(registers.pc).or_default();
                    if !rule.reached(count) {
                        continue;
                    }
                    let count = *count;
                    self.stop_reason = Some(crate::i18n::tf!("Stopped on its hit number {count}"));
                }
            } else {
                self.stop_reason = None;
            }
            self.paused = true;
            self.stopped = Some(registers.pc);
            break;
        }
        // The frame's sound, to the speaker, or let go of if there isn't one or it's muted.
        while let Some(sample) = self.emulator.next_audio_sample() {
            #[cfg(test)]
            {
                self.loudest = self.loudest.max(sample.left.abs()).max(sample.right.abs());
            }
            if let Some(speaker) = self.speaker.as_ref().filter(|_| !self.muted) {
                speaker.push(sample.left, sample.right);
            }
        }
        Ok(())
    }

    /// The registers as they are now.
    pub fn registers(&mut self) -> Registers {
        let mut h = Vec::new();
        if self.emulator.save_snapshot(SnapshotRecorder::Sna(Recording(&mut h))).is_err() || h.len() < 27 {
            return Registers::default();
        }
        let word = |at: usize| u16::from_le_bytes([h[at], h[at + 1]]);
        let sp = word(23);
        // A 48K snapshot keeps PC on the stack; a 128K one after the first three banks.
        let (pc, sp) = if h.len() == 49179 {
            let at = 27 + sp.wrapping_sub(0x4000) as usize;
            (h.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])), sp.wrapping_add(2))
        } else {
            (word(27 + 3 * 16384), sp)
        };
        Registers { i: h[0], hl2: word(1), de2: word(3), bc2: word(5), af2: word(7), hl: word(9), de: word(11), bc: word(13), iy: word(15), ix: word(17), iff: h[19] & 4 != 0, r: h[20], af: word(21), sp, im: h[25], pc }
    }

    /// A snapshot (.sna) of the machine as it is.
    pub fn snapshot(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let _ = self.emulator.save_snapshot(SnapshotRecorder::Sna(Recording(&mut bytes)));
        bytes
    }

    /// A program loaded from its tape and about to run its first instruction, at `start`, as a snapshot: for an
    /// emulator that can't load a tape while it's being debugged.
    pub fn snapshot_at(run: &Runnable, start: u16) -> Result<Vec<u8>, String> {
        let mut machine = BuiltIn::start_with(run, None)?;
        machine.set_breakpoints([start]);
        for _ in 0..50 * 60 {
            machine.frame()?;
            if machine.stopped == Some(start) {
                machine.set_breakpoints([]);
                return Ok(machine.snapshot());
            }
        }
        Err(crate::i18n::tr("The program didn't start from its tape within a minute.").into())
    }

    /// For the tests: the T-states into the frame at which an address is reached, from now on, read by `reached`.
    #[cfg(test)]
    pub fn time(&mut self, address: u16) {
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.timed = Some((address, None));
        }
    }

    /// When the address given to `time` was last reached, in T-states from the start of its frame.
    #[cfg(test)]
    pub fn reached(&mut self) -> Option<usize> {
        self.emulator.debug_interface().and_then(|breaks| breaks.timed.and_then(|(_, when)| when))
    }

    /// The addresses to stop at.
    pub fn set_breakpoints(&mut self, addresses: impl IntoIterator<Item = u16>) {
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.at = addresses.into_iter().collect();
        }
    }

    /// Debugging a BASIC program: the lines to stop at, or None to stop debugging it.
    pub fn set_basic_breakpoints(&mut self, lines: Option<std::collections::BTreeSet<u16>>) {
        let on = lines.is_some();
        if let Some(line) = self.first_statement.filter(|line| lines.as_ref().is_some_and(|l| l.contains(line))) {
            self.first_statement = None;
            self.basic_stopped = Some((line, 1));
            self.basic_last = Some((line, 1));
            self.paused = true;
            self.stopped = Some(self.quick_registers().pc);
        }
        self.basic_lines = lines;
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.basic_at = if on { [crate::zx_basic_debug::STATEMENT_48, crate::zx_basic_debug::STATEMENT_128].into() } else { Default::default() };
        }
    }

    /// Starts counting where the time goes, afresh, or stops.
    pub fn set_profiling(&mut self, on: bool) {
        if let Some(breaks) = self.emulator.debug_interface() {
            match (on, breaks.profile.as_mut()) {
                (true, _) => breaks.profile = Some(Box::default()),
                (false, Some(profile)) => profile.counting = false,
                (false, None) => {}
            }
        }
    }

    /// What's been counted so far, while profiling: T-states and runs at each address.
    pub fn profile(&mut self) -> Option<(Vec<u64>, Vec<u64>)> {
        let breaks = self.emulator.debug_interface()?;
        breaks.profile.as_ref().map(|p| (p.t_states.clone(), p.runs.clone()))
    }

    pub fn profiling(&mut self) -> bool {
        self.emulator.debug_interface().is_some_and(|b| b.profile.as_ref().is_some_and(|p| p.counting))
    }

    /// Stops before the next BASIC statement, wherever the program is.
    pub fn pause_basic(&mut self) {
        self.basic_step = true;
    }

    /// Runs the next BASIC statement, and stops before the one after.
    pub fn step_basic(&mut self) -> Result<(), String> {
        self.basic_step = true;
        self.basic_stopped = None;
        self.run_until_stopped()
    }

    fn is_128(&self) -> bool {
        // The 128K's own BASIC ROM is at 0 while BANKM's bit 4 is clear; a 48K has no BANKM to speak of.
        self.machine_128
    }

    /// What breakpoints must be true to stop, by address, and the labels they may name.
    pub fn set_conditions(&mut self, conditions: std::collections::BTreeMap<u16, String>, labels: Option<std::sync::Arc<std::collections::BTreeMap<String, i64>>>) {
        self.conditions = conditions;
        self.labels = labels;
    }

    /// The addresses whose writing stops it.
    #[cfg(test)]
    pub fn set_write_watches(&mut self, addresses: impl IntoIterator<Item = u16>) {
        self.set_watchpoints(addresses.into_iter().enumerate().map(|(id, a)| crate::watchpoints::Resolved::write_to(id, u32::from(a))).collect());
    }

    /// The watchpoints: reads and writes of places in memory, each with a rule for the value.
    pub fn set_watchpoints(&mut self, list: Vec<crate::watchpoints::Resolved>) {
        let watched = list.iter().map(|w| (w.start.min(0xFFFF) as u16, w.end.min(0xFFFF) as u16, w.access)).collect();
        let emulator = &self.emulator;
        self.debug.watcher.set(list, &|a| emulator.peek(a as u16));
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.watched = watched;
        }
    }

    /// The addresses whose writes are stopped, for the trainer.
    pub fn set_blocked(&mut self, addresses: impl IntoIterator<Item = u16>) {
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.blocked = addresses.into_iter().collect();
        }
    }

    /// The lines the program has written to the debug console port since last asked.
    pub fn take_console(&mut self) -> Vec<String> {
        self.emulator.debug_interface().map_or_else(Vec::new, |breaks| breaks.console.take())
    }

    /// What each breakpoint does beyond its condition: stop on the Nth time, every Nth, or only count.
    pub fn set_hit_rules(&mut self, rules: std::collections::BTreeMap<u16, crate::watchpoints::HitRule>) {
        self.debug.hit_rules = rules;
    }

    /// How often each breakpoint with a hit rule has been reached, by address.
    pub fn hit_counts(&self) -> &std::collections::BTreeMap<u16, u64> {
        &self.debug.hit_counts
    }

    /// The frame it is on, and how many instructions have run since it last stopped.
    pub fn debug_counts(&mut self) -> (u64, u64) {
        let instructions = self.emulator.debug_interface().map_or(0, |b| b.instructions);
        (self.debug.frames, instructions)
    }

    /// All 64K, as they are now.
    pub fn memory(&self) -> Vec<u8> {
        (0..=0xFFFFu16).map(|a| self.emulator.peek(a)).collect()
    }

    /// The registers, read straight from the Z80 (IM aside, which only a snapshot says).
    pub fn quick_registers(&self) -> Registers {
        let ([af, bc, de, hl, ix, iy, sp, pc, af2, bc2, de2, hl2], i, r, iff) = self.emulator.z80_registers();
        Registers { af, bc, de, hl, ix, iy, sp, pc, af2, bc2, de2, hl2, i, r, iff, im: 0 }
    }

    /// Carries on from where it stopped.
    pub fn carry_on(&mut self) {
        self.reset_instructions();
        self.stopped = None;
        self.stop_reason = None;
        self.basic_stopped = None;
        self.paused = false;
    }

    /// Runs one instruction, and stops again.
    pub fn step(&mut self) -> Result<(), String> {
        self.reset_instructions();
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.step = true;
        }
        self.run_until_stopped()
    }

    /// Runs one instruction, or a whole CALL or RST and what it calls, and stops again.
    pub fn step_over(&mut self) -> Result<(), String> {
        let pc = self.registers().pc;
        let op = self.peek(pc);
        let length = match op {
            0xCD | 0xC4 | 0xCC | 0xD4 | 0xDC | 0xE4 | 0xEC | 0xF4 | 0xFC => 3,
            op if op & 0xC7 == 0xC7 => 1,
            // DJNZ and LDIR, and the like, which repeat: on to what follows them.
            0x10 => 2,
            0xED if matches!(self.peek(pc.wrapping_add(1)), 0xB0..=0xB3 | 0xB8..=0xBB) => 2,
            _ => return self.step(),
        };
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.once = Some(pc.wrapping_add(length));
        }
        self.run_until_stopped()
    }

    fn reset_instructions(&mut self) {
        if let Some(breaks) = self.emulator.debug_interface() {
            breaks.instructions = 0;
        }
    }

    /// Runs until it stops, a second's worth at most; if it doesn't stop by then, it's left running.
    fn run_until_stopped(&mut self) -> Result<(), String> {
        self.stopped = None;
        self.paused = false;
        for _ in 0..50 {
            self.frame()?;
            if self.stopped.is_some() {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Whether it's being heard: it has a speaker, which isn't muted, hushed by a newer sound, or its machine paused.
    pub fn heard(&self) -> bool {
        !self.muted && !self.paused && self.stopped.is_none() && self.speaker.as_ref().is_some_and(|s| !s.hushed())
    }

    /// Lets a newer sound have the speakers (it keeps running), or takes them up again.
    pub fn hush(&self, on: bool) {
        if let Some(speaker) = &self.speaker {
            speaker.hush(on);
        }
    }

    /// Whether it makes sound at all.
    pub fn has_speaker(&self) -> bool {
        self.speaker.is_some()
    }

    /// Mutes or unmutes it; muting lets go of the sound waiting.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(speaker) = &self.speaker {
            speaker.clear();
        }
    }

    /// The picture, border and all, as red, green, blue and alpha, `WIDTH` by `HEIGHT`.
    pub fn picture(&mut self) -> &[u8] {
        let border = &self.emulator.border_buffer().rgba;
        self.picture.copy_from_slice(border);
        let screen = &self.emulator.screen_buffer().rgba;
        for row in 0..192 {
            let to = ((SCREEN_TOP + row) * WIDTH + SCREEN_LEFT) * 4;
            self.picture[to..to + 256 * 4].copy_from_slice(&screen[row * 256 * 4..(row + 1) * 256 * 4]);
        }
        &self.picture
    }

    pub fn peek(&self, address: u16) -> u8 {
        self.emulator.peek(address)
    }

    /// Writes to memory; writes to the ROM are let go, as on a real Spectrum.
    pub fn poke(&mut self, address: u16, values: &[u8]) {
        let actions: Vec<rustzx_core::poke::PokeAction> = values.iter().enumerate().map(|(i, value)| (address.wrapping_add(i as u16), *value)).filter(|(at, _)| *at >= 0x4000).map(|(at, value)| rustzx_core::poke::PokeAction::mem(at, value)).collect();
        struct Many(Vec<rustzx_core::poke::PokeAction>);
        impl rustzx_core::poke::Poke for Many {
            fn actions(&self) -> &[rustzx_core::poke::PokeAction] {
                &self.0
            }
        }
        self.emulator.execute_poke(Many(actions));
    }

    /// The screen as text, each character cell matched against the ROM's font, as printed or inverse. A cell
    /// that isn't a character (a graphic, a user-defined one) is a full stop, unless it's empty.
    #[cfg(test)]
    pub fn screen_text(&self) -> Vec<String> {
        screen_text(|address| self.peek(address))
    }

    /// The Kempston joystick moved or let go: up, down, left, right or fire.
    pub fn kempston(&mut self, control: &str, pressed: bool) {
        use rustzx_core::zx::joy::kempston::KempstonKey;
        let key = match control {
            "up" => KempstonKey::Up,
            "down" => KempstonKey::Down,
            "left" => KempstonKey::Left,
            "right" => KempstonKey::Right,
            _ => KempstonKey::Fire,
        };
        self.emulator.send_kempston_key(key, pressed);
    }

    /// A key on the Spectrum's own keyboard pressed or let go, for game keys and the like.
    pub fn key(&mut self, key: ZXKey, pressed: bool) {
        if pressed {
            self.emulator.send_key(key, true);
            self.held.push(key);
        } else {
            self.held.retain(|k| !same(*k, key));
            if !self.on_board(key) {
                self.emulator.send_key(key, false);
            }
        }
    }

    fn on_board(&self, key: ZXKey) -> bool {
        self.board.as_ref().is_some_and(|b| b.keys.iter().any(|k| same(*k, key)))
    }

    /// Keys pressed together on the drawn keyboard, held until `board_up`. Any held there before are let go first.
    pub fn board_down(&mut self, keys: Vec<ZXKey>) {
        self.board_release();
        for key in &keys {
            self.emulator.send_key(*key, true);
        }
        self.board = Some(BoardPress { keys, frames: 0, let_go: false });
    }

    /// The mouse button let go on the drawn keyboard: its keys go up once they've been down long enough to be seen.
    pub fn board_up(&mut self) {
        if let Some(press) = &mut self.board {
            press.let_go = true;
        }
    }

    /// Whether the drawn keyboard has a key down.
    pub fn board_held(&self) -> bool {
        self.board.is_some()
    }

    fn board_tick(&mut self) {
        let Some(press) = &mut self.board else {
            return;
        };
        press.frames += 1;
        if press.let_go && press.frames >= 4 {
            self.board_release();
        }
    }

    fn board_release(&mut self) {
        for key in self.board.take().map(|b| b.keys).unwrap_or_default() {
            if !self.held.iter().any(|k| same(*k, key)) {
                self.emulator.send_key(key, false);
            }
        }
    }

    pub fn compound(&mut self, key: CompoundKey, pressed: bool) {
        self.emulator.send_compound_key(key, pressed);
    }

    /// Whether it runs OpticOS rather than Sinclair's BASIC.
    pub fn is_opticos(&self) -> bool {
        self.opticos
    }

    /// Types a character, with Caps Shift or Symbol Shift as the Spectrum needs for it. Under OpticOS, its own
    /// characters too: ` with Symbol Shift and X, and [ ] { } \ | ~ through its Extended mode.
    pub fn type_char(&mut self, c: char) -> bool {
        if self.opticos
            && let Some(presses) = opticos_keys_for(c)
        {
            for keys in presses {
                self.taps.push_back(Tap { keys, frames: 0 });
            }
            return true;
        }
        let Some(keys) = keys_for(c) else {
            return false;
        };
        self.taps.push_back(Tap { keys, frames: 0 });
        true
    }

    /// Typing is a few frames of each key down, then a few up, so the ROM sees each one.
    fn press_taps(&mut self) {
        let Some(tap) = self.taps.front_mut() else {
            return;
        };
        tap.frames += 1;
        match tap.frames {
            1 => {
                for key in tap.keys.clone() {
                    self.emulator.send_key(key, true);
                }
            }
            4 => {
                for key in tap.keys.clone() {
                    self.emulator.send_key(key, false);
                }
            }
            7.. => {
                self.taps.pop_front();
            }
            _ => {}
        }
    }

    /// Lets go of every key, as when the panel loses the keyboard.
    pub fn release_all(&mut self) {
        for key in std::mem::take(&mut self.held) {
            self.emulator.send_key(key, false);
        }
        for control in ["up", "down", "left", "right", "fire"] {
            self.kempston(control, false);
        }
    }

    /// Whether characters are still being typed.
    #[cfg(test)]
    pub fn typing(&self) -> bool {
        !self.taps.is_empty()
    }
}

/// A Spectrum's screen as text, read through `peek`: 24 rows of 32 cells, each matched against the font in the
/// ROM at 0x3D00, the right way round or inverse.
pub fn screen_text(peek: impl Fn(u16) -> u8) -> Vec<String> {
    let font: Vec<[u8; 8]> = (0..96u16).map(|c| std::array::from_fn(|line| peek(0x3D00 + c * 8 + line as u16))).collect();
    (0..24)
        .map(|row| {
            let text: String = (0..32)
                .map(|column| {
                    let cell: [u8; 8] = std::array::from_fn(|line| {
                        let y = row * 8 + line;
                        peek((0x4000 + ((y & 0xC0) << 5) + ((y & 7) << 8) + ((y & 0x38) << 2) + column) as u16)
                    });
                    let inverse = cell.map(|b| !b);
                    match font.iter().position(|glyph| *glyph == cell || *glyph == inverse) {
                        Some(index) => char::from(0x20 + index as u8),
                        None if cell == [0; 8] || inverse == [0; 8] => ' ',
                        None => '.',
                    }
                })
                .collect();
            text.trim_end().to_string()
        })
        .collect()
}

/// The Spectrum keys for a character: a letter's own key (with Caps Shift for a capital), a digit's, or a symbol's
/// key with Symbol Shift.
pub fn keys_for(c: char) -> Option<Vec<ZXKey>> {
    use ZXKey::*;
    let letter = |c: char| -> Option<ZXKey> {
        Some(match c.to_ascii_lowercase() {
            'a' => A,
            'b' => B,
            'c' => C,
            'd' => D,
            'e' => E,
            'f' => F,
            'g' => G,
            'h' => H,
            'i' => I,
            'j' => J,
            'k' => K,
            'l' => L,
            'm' => M,
            'n' => N,
            'o' => O,
            'p' => P,
            'q' => Q,
            'r' => R,
            's' => S,
            't' => T,
            'u' => U,
            'v' => V,
            'w' => W,
            'x' => X,
            'y' => Y,
            'z' => Z,
            '0' => N0,
            '1' => N1,
            '2' => N2,
            '3' => N3,
            '4' => N4,
            '5' => N5,
            '6' => N6,
            '7' => N7,
            '8' => N8,
            '9' => N9,
            _ => return None,
        })
    };
    if c.is_ascii_lowercase() || c.is_ascii_digit() {
        return letter(c).map(|key| vec![key]);
    }
    if c.is_ascii_uppercase() {
        return letter(c).map(|key| vec![Shift, key]);
    }
    let symbol = match c {
        ' ' => return Some(vec![Space]),
        '\n' | '\r' => return Some(vec![Enter]),
        '!' => N1,
        '@' => N2,
        '#' => N3,
        '$' => N4,
        '%' => N5,
        '&' => N6,
        '\'' => N7,
        '(' => N8,
        ')' => N9,
        '_' => N0,
        '<' => R,
        '>' => T,
        ';' => O,
        '"' => P,
        '^' => H,
        '-' => J,
        '+' => K,
        '=' => L,
        ':' => Z,
        '?' => C,
        '/' => V,
        '*' => B,
        ',' => N,
        '.' => M,
        _ => return None,
    };
    Some(vec![SymShift, symbol])
}

/// The keys OpticOS takes for the characters it has that Sinclair's BASIC types otherwise or not at all: the
/// backquote on Symbol Shift and X (where Sinclair has £), and its Extended mode's [ ] { } \ | ~, as Caps Shift
/// with Symbol Shift and then the key. Each is a press of keys together, in order.
pub fn opticos_keys_for(c: char) -> Option<Vec<Vec<ZXKey>>> {
    use ZXKey::*;
    let extended = match c {
        '`' => return Some(vec![vec![SymShift, X]]),
        '[' => Y,
        ']' => U,
        '{' => F,
        '}' => G,
        '\\' => D,
        '|' => S,
        '~' => A,
        _ => return None,
    };
    Some(vec![vec![Shift, SymShift], vec![extended]])
}

/// A Z80 snapshot as an SNA snapshot, which rustzx loads. Every version of Z80 is read, compressed or not, for the
/// 48K and the 128K.
pub fn z80_to_sna(z80: &[u8]) -> Result<Vec<u8>, String> {
    let short = || crate::i18n::tr("This Z80 snapshot is cut short.").to_string();
    let header = z80.get(..30).ok_or_else(short)?;
    let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let flags1 = if header[12] == 0xFF { 1 } else { header[12] };
    let mut pc = word(6);
    // 48K memory from 0x4000, or the 128K's eight banks.
    let mut ram48 = vec![0u8; 0xC000];
    let mut banks: Vec<Option<Vec<u8>>> = vec![None; 8];
    let mut port_7ffd = 0u8;
    let mut is_128 = false;
    if pc != 0 {
        let data = &z80[30..];
        let memory = if flags1 & 0x20 != 0 { decompress(data, Some(0xC000))? } else { data.to_vec() };
        let n = memory.len().min(0xC000);
        ram48[..n].copy_from_slice(&memory[..n]);
    } else {
        let extra = usize::from(u16::from_le_bytes([*z80.get(30).ok_or_else(short)?, *z80.get(31).ok_or_else(short)?]));
        let ext = z80.get(32..32 + extra).ok_or_else(short)?;
        pc = u16::from_le_bytes([ext[0], ext[1]]);
        let hardware = ext[2];
        is_128 = if extra == 23 { matches!(hardware, 3 | 4 | 12) } else { matches!(hardware, 4..=6 | 12) };
        port_7ffd = ext[3];
        let mut at = 32 + extra;
        while at + 3 <= z80.len() {
            let length = usize::from(u16::from_le_bytes([z80[at], z80[at + 1]]));
            let page = z80[at + 2];
            at += 3;
            let (data, used) = if length == 0xFFFF { (z80.get(at..at + 0x4000).ok_or_else(short)?.to_vec(), 0x4000) } else { (decompress(z80.get(at..at + length).ok_or_else(short)?, None)?, length) };
            at += used;
            if is_128 {
                if (3..=10).contains(&page) {
                    banks[usize::from(page - 3)] = Some(data);
                }
            } else {
                let offset = match page {
                    8 => 0x0000,
                    4 => 0x4000,
                    5 => 0x8000,
                    _ => continue,
                };
                let n = data.len().min(0x4000);
                ram48[offset..offset + n].copy_from_slice(&data[..n]);
            }
        }
    }
    // The SNA header: registers in its own order.
    let r = (header[11] & 0x7F) | ((flags1 & 1) << 7);
    let mut sna = vec![
        header[10], // I
        header[19], header[20], // HL'
        header[17], header[18], // DE'
        header[15], header[16], // BC'
        header[22], header[21], // F', A'
        header[4], header[5], // HL
        header[13], header[14], // DE
        header[2], header[3], // BC
        header[23], header[24], // IY
        header[25], header[26], // IX
        if header[28] != 0 { 4 } else { 0 }, // IFF2
        r,
        header[1], header[0], // F, A
    ];
    let mut sp = word(8);
    let im = header[29] & 3;
    let border = (flags1 >> 1) & 7;
    if !is_128 {
        // A 48K SNA has PC on the stack.
        sp = sp.wrapping_sub(2);
        if sp >= 0x4000 {
            let at = usize::from(sp - 0x4000);
            ram48[at] = (pc & 0xFF) as u8;
            if at + 1 < ram48.len() {
                ram48[at + 1] = (pc >> 8) as u8;
            }
        }
        sna.extend_from_slice(&sp.to_le_bytes());
        sna.extend_from_slice(&[im, border]);
        sna.extend_from_slice(&ram48);
        return Ok(sna);
    }
    sna.extend_from_slice(&sp.to_le_bytes());
    sna.extend_from_slice(&[im, border]);
    let paged = usize::from(port_7ffd & 7);
    let bank = |n: usize| banks[n].clone().unwrap_or_else(|| vec![0; 0x4000]);
    sna.extend(bank(5));
    sna.extend(bank(2));
    sna.extend(bank(paged));
    sna.extend_from_slice(&pc.to_le_bytes());
    sna.extend_from_slice(&[port_7ffd, 0]);
    for n in [0, 1, 3, 4, 6, 7] {
        if n != paged {
            sna.extend(bank(n));
        }
    }
    Ok(sna)
}

/// Undoes the Z80 format's run-length coding: ED ED, a count and a byte stand for that many of the byte.
fn decompress(data: &[u8], most: Option<usize>) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(most.unwrap_or(0x4000));
    let mut i = 0;
    while i < data.len() {
        if most.is_some_and(|most| out.len() >= most) {
            break;
        }
        if data[i] == 0xED && data.get(i + 1) == Some(&0xED) {
            let count = *data.get(i + 2).ok_or(crate::i18n::tr("This Z80 snapshot is cut short."))?;
            let value = *data.get(i + 3).ok_or(crate::i18n::tr("This Z80 snapshot is cut short."))?;
            out.extend(std::iter::repeat_n(value, usize::from(count)));
            i += 4;
        } else if most.is_some() && data[i..].starts_with(&[0x00, 0xED, 0xED, 0x00]) {
            break;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    Ok(out)
}

/// A TZX tape's data blocks as a TAP tape. Standard blocks carry over exactly; turbo and pure data blocks keep
/// their bytes, which loads them if they're in the ROM's own format. Other blocks, such as pauses and text, are
/// left out.
pub fn tzx_to_tap(tzx: &[u8]) -> Result<Vec<u8>, String> {
    if !tzx.starts_with(b"ZXTape!\x1A") {
        return Err(crate::i18n::tr("This isn't a TZX tape.").into());
    }
    let short = || crate::i18n::tr("This TZX tape is cut short.").to_string();
    let n16 = |at: usize| -> Result<usize, String> { Ok(usize::from(u16::from_le_bytes([*tzx.get(at).ok_or_else(short)?, *tzx.get(at + 1).ok_or_else(short)?]))) };
    let n24 = |at: usize| -> Result<usize, String> { Ok(n16(at)? | usize::from(*tzx.get(at + 2).ok_or_else(short)?) << 16) };
    let n32 = |at: usize| -> Result<usize, String> { Ok(n16(at)? | n16(at + 2)? << 16) };
    let mut tap = Vec::new();
    let mut push = |data: &[u8]| {
        tap.extend_from_slice(&(data.len() as u16).to_le_bytes());
        tap.extend_from_slice(data);
    };
    let mut at = 10;
    while at < tzx.len() {
        let id = tzx[at];
        at += 1;
        let skip = match id {
            0x10 => {
                let length = n16(at + 2)?;
                push(tzx.get(at + 4..at + 4 + length).ok_or_else(short)?);
                4 + length
            }
            0x11 => {
                let length = n24(at + 15)?;
                push(tzx.get(at + 18..at + 18 + length).ok_or_else(short)?);
                18 + length
            }
            0x14 => {
                let length = n24(at + 7)?;
                push(tzx.get(at + 10..at + 10 + length).ok_or_else(short)?);
                10 + length
            }
            0x12 => 4,
            0x13 => 1 + 2 * usize::from(*tzx.get(at).ok_or_else(short)?),
            0x15 => 8 + n24(at + 5)?,
            0x18 | 0x19 => 4 + n32(at)?,
            0x20 | 0x23 | 0x24 => 2,
            0x21 | 0x30 => 1 + usize::from(*tzx.get(at).ok_or_else(short)?),
            0x22 | 0x25 | 0x27 => 0,
            0x26 => 2 + 2 * n16(at)?,
            0x28 | 0x32 => 2 + n16(at)?,
            0x2A => 4,
            0x2B => 5,
            0x31 => 2 + usize::from(*tzx.get(at + 1).ok_or_else(short)?),
            0x33 => 1 + 3 * usize::from(*tzx.get(at).ok_or_else(short)?),
            0x35 => 20 + n32(at + 16)?,
            0x5A => 9,
            other => return Err(crate::i18n::tf!("This TZX tape has a block (ID {other:#04X}) the built-in Spectrum can't read.")),
        };
        at += skip;
    }
    if tap.is_empty() {
        return Err(crate::i18n::tr("This TZX tape has nothing on it the built-in Spectrum can load.").into());
    }
    Ok(tap)
}

#[cfg(test)]
mod tests {

    /// OpticOS boots in the built-in Spectrum, LOAD "" is typed, and an OpticBASIC program typed in Limoniter loads
    /// and runs: its PRINT ends up on the screen's bitmap, and the program sits where OpticOS keeps it.
    #[test]
    fn opticos_boots_loads_and_runs_an_opticbasic_program() {
        let lines = ["CLS", "FOR i = 1 TO 5", "PRINT i * 7", "NEXT"];
        let run = Runnable::from_listing(&lines, crate::basic::Machine::OpticOs, "sevens").unwrap();
        assert_eq!((run.machine, run.format), (Machine::OpticOs, Format::Tap));
        let mut spectrum = BuiltIn::start(&run).unwrap();
        assert_eq!(spectrum.peek(0), crate::opticos_rom::current().bytes[0], "OpticOS's ROM, not Sinclair's");
        assert!(spectrum.is_opticos(), "the keyboard under its screen shows OpticOS's keys");
        // OpticOS's own characters: the backquote on Symbol Shift and X, and Extended mode once for [.
        assert_eq!(format!("{:?}", opticos_keys_for('`')), "Some([[SymShift, X]])");
        assert_eq!(format!("{:?}", opticos_keys_for('[')), "Some([[Shift, SymShift], [Y]])");
        assert!(opticos_keys_for('a').is_none());
        for _ in 0..600 {
            spectrum.frame().unwrap();
        }
        let program = crate::opticbasic::tokenise(&lines).unwrap();
        let loaded: Vec<u8> = (0..program.len() as u16).map(|i| spectrum.peek(0x5DF0 + i)).collect();
        assert_eq!(loaded, program, "loaded at PROG");
        let ink = (0x4000..0x5800u16).filter(|a| spectrum.peek(*a) != 0).count();
        assert!(ink > 20, "something was printed ({ink} bytes of the bitmap set)");
    }

    use super::*;
    use std::sync::Arc;

    fn tape_of(lines: &[&str]) -> Runnable {
        Runnable::from_listing(lines, crate::basic::Machine::Spectrum, "test").unwrap()
    }

    /// Runs frames until the screen says something, or gives up.
    fn run_until(machine: &mut BuiltIn, frames: usize, mut done: impl FnMut(&BuiltIn) -> bool) -> bool {
        for _ in 0..frames {
            machine.frame().unwrap();
            if done(machine) {
                return true;
            }
        }
        false
    }

    /// The character cell's 8 bytes of the Spectrum screen, row by row, at a text position.
    fn cell(machine: &BuiltIn, row: usize, column: usize) -> [u8; 8] {
        let mut bytes = [0u8; 8];
        for (line, byte) in bytes.iter_mut().enumerate() {
            let y = row * 8 + line;
            let address = 0x4000 + ((y & 0xC0) << 5) + ((y & 7) << 8) + ((y & 0x38) << 2) + column;
            *byte = machine.peek(address as u16);
        }
        bytes
    }

    /// The ROM's own picture of a character, from its font at 0x3D00.
    fn glyph(machine: &BuiltIn, c: char) -> [u8; 8] {
        let mut bytes = [0u8; 8];
        for (line, byte) in bytes.iter_mut().enumerate() {
            *byte = machine.peek(0x3D00 + (c as u16 - 0x20) * 8 + line as u16);
        }
        bytes
    }

    /// Whether some text is on the screen, anywhere, in the ROM's font.
    fn on_screen(machine: &BuiltIn, text: &str) -> bool {
        let glyphs: Vec<[u8; 8]> = text.chars().map(|c| glyph(machine, c)).collect();
        (0..24).any(|row| (0..=32 - glyphs.len()).any(|column| glyphs.iter().enumerate().all(|(i, g)| cell(machine, row, column + i) == *g)))
    }

    #[test]
    fn a_listing_runs_on_the_built_in_spectrum_and_prints() {
        let run = tape_of(&["10 PRINT \"HELLO\"", "20 STOP"]);
        let mut machine = BuiltIn::start(&run).unwrap();
        // It loads by itself from the tape, at once, and runs: HELLO is there within a second.
        let printed = run_until(&mut machine, 50, |m| on_screen(m, "HELLO"));
        assert!(printed, "HELLO was printed");
        assert_eq!(machine.picture().len(), WIDTH * HEIGHT * 4);
    }

    #[test]
    fn typing_reaches_the_spectrum() {
        let run = tape_of(&["10 PRINT \"READY\"", "20 INPUT a$", "30 PRINT a$"]);
        let mut machine = BuiltIn::start(&run).unwrap();
        // Wait for the program to be running, and a moment more for INPUT.
        assert!(run_until(&mut machine, 50 * 30, |m| on_screen(m, "READY")));
        run_until(&mut machine, 25, |_| false);
        for c in "Hi!\n".chars() {
            assert!(machine.type_char(c));
        }
        let printed = run_until(&mut machine, 50 * 5, |m| !m.typing() && on_screen(m, "Hi!"));
        assert!(printed, "what was typed was printed, capital and symbol too");
    }

    #[test]
    fn keys_clicked_on_the_drawn_keyboard_reach_the_spectrum() {
        let run = tape_of(&["10 PRINT \"READY\"", "20 INPUT a$", "30 PRINT a$"]);
        let mut machine = BuiltIn::start(&run).unwrap();
        assert!(run_until(&mut machine, 50 * 30, |m| on_screen(m, "READY")));
        run_until(&mut machine, 25, |_| false);
        // Quick clicks, down and up before a frame has run: Caps Shift and H, then Symbol Shift and 1, then Enter.
        for keys in [vec![ZXKey::Shift, ZXKey::H], vec![ZXKey::SymShift, ZXKey::N1], vec![ZXKey::Enter]] {
            machine.board_down(keys);
            // The computer's own keyboard letting go of Symbol Shift doesn't let go of one clicked.
            machine.key(ZXKey::SymShift, false);
            machine.board_up();
            run_until(&mut machine, 10, |_| false);
            assert!(!machine.board_held(), "let go once seen");
        }
        assert!(run_until(&mut machine, 50 * 2, |m| on_screen(m, "H!")), "clicked keys typed H!");
    }

    #[test]
    fn programs_stop_at_breakpoints_and_step() {
        // A program at 32768: three instructions, a CALL, and a loop; loaded by a tape's BASIC loader.
        let assembly = crate::asm::assemble(&crate::asm::z80::Z80, std::path::Path::new("t.asm"), "  org 32768\nstart: ld a,7\n  ld bc,$1234\n  call sub\n  ld de,$5678\nloop: jr loop\nsub: ld hl,$abcd\n  ret\n", &|_| Err(crate::i18n::tr("no").into()));
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let tape = crate::asm::output::spectrum_tape(&assembly, "t").unwrap();
        let run = Runnable { machine: Machine::Spectrum48, format: Format::Tap, name: "t.tap".into(), bytes: std::sync::Arc::new(tape) };
        let mut machine = BuiltIn::start(&run).unwrap();
        machine.set_breakpoints([0x8002]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()), "it stops");
        let r = machine.registers();
        assert_eq!((machine.stopped, r.pc, r.af >> 8), (Some(0x8002), 0x8002, 7), "before LD BC, after LD A");
        // Frames don't run while it's stopped.
        machine.catch_up().unwrap();
        assert_eq!(machine.registers().pc, 0x8002);
        machine.step().unwrap();
        assert_eq!((machine.stopped, machine.registers().bc), (Some(0x8005), 0x1234));
        // Stepping into the CALL, then over the next CALL from the start again.
        machine.step().unwrap();
        assert_eq!(machine.stopped, Some(0x800D), "in sub");
        machine.step().unwrap();
        assert_eq!(machine.registers().hl, 0xABCD);
        machine.step().unwrap();
        assert_eq!(machine.stopped, Some(0x8008), "back after the CALL");
        machine.set_breakpoints([0x8005]);
        machine.registers();
        machine.carry_on();
        // It loops forever without stopping again, so stepping over from the loop goes nowhere new.
        run_until(&mut machine, 10, |_| false);
        assert!(machine.stopped.is_none());
        machine.set_breakpoints([0x800B]);
        assert!(run_until(&mut machine, 10, |m| m.stopped.is_some()));
        assert_eq!(machine.stopped, Some(0x800B), "at the loop");
        assert_eq!(machine.registers().de, 0x5678);
    }

    #[test]
    fn conditions_write_watches_and_the_call_stack() {
        let source = "  org 32768\nstart: ld b,5\nloop: ld a,b\n  call sub\n  djnz loop\n  ld (count),a\ndone: jr done\nsub: ld (total),a\n  ret\ncount: db 0\ntotal: db 0\n";
        let assembly = crate::asm::assemble(&crate::asm::z80::Z80, std::path::Path::new("t.asm"), source, &|_| Err(crate::i18n::tr("no").into()));
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let at = |name: &str| assembly.symbols[name] as u16;
        let tape = crate::asm::output::spectrum_tape(&assembly, "t").unwrap();
        let run = Runnable { machine: Machine::Spectrum48, format: Format::Tap, name: "t.tap".into(), bytes: std::sync::Arc::new(tape) };
        let mut machine = BuiltIn::start(&run).unwrap();
        let labels = Some(std::sync::Arc::new(assembly.symbols.clone()));
        // At loop only once B is 2.
        machine.set_breakpoints([at("loop")]);
        machine.set_conditions([(at("loop"), "B=2".to_string())].into(), labels.clone());
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!((machine.stopped, machine.registers().bc >> 8), (Some(at("loop")), 2), "passed by while B was 5, 4 and 3");
        assert_eq!(machine.stop_reason.as_deref(), Some("Stopped because B=2"));
        // Then at sub, with no condition.
        machine.set_breakpoints([at("sub")]);
        machine.set_conditions(Default::default(), labels.clone());
        machine.carry_on();
        assert!(run_until(&mut machine, 50, |m| m.stopped.is_some()));
        assert_eq!(machine.stopped, Some(at("sub")));
        let registers = machine.quick_registers();
        assert_eq!(registers, Registers { im: 0, ..machine.registers() }, "the quick way reads the same registers");
        let frames = crate::debug_panel::call_stack(registers.sp, &|a| machine.peek(a));
        assert_eq!(frames.first().map(|f| f.call), Some(at("loop") + 1), "called from the CALL after LD A,B");
        // Writing count stops it, after the instruction that did.
        machine.set_breakpoints([]);
        machine.set_write_watches([at("count")]);
        machine.carry_on();
        assert!(run_until(&mut machine, 50, |m| m.stopped.is_some()));
        assert_eq!(machine.stopped, Some(at("done")));
        assert_eq!(machine.peek(at("count")), 1);
        assert_eq!(machine.stop_reason.as_deref(), Some(&*format!("Stopped by watchpoint 1: write to ${:04X} (8 bits) by the instruction at ${:04X}, $00 becoming $01", at("count"), at("done") - 3)));
        assert_eq!(machine.peek(at("total")), 1, "total was written too, but isn't watched");
    }

    /// A built-in Spectrum running a small program, with the labels it was assembled with.
    fn spectrum_running(source: &str) -> (BuiltIn, std::collections::BTreeMap<String, i64>) {
        let assembly = crate::asm::assemble(&crate::asm::z80::Z80, std::path::Path::new("t.asm"), source, &|_| Err(crate::i18n::tr("no").into()));
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let tape = crate::asm::output::spectrum_tape(&assembly, "t").unwrap();
        let run = Runnable { machine: Machine::Spectrum48, format: Format::Tap, name: "t.tap".into(), bytes: std::sync::Arc::new(tape) };
        let mut machine = BuiltIn::start(&run).unwrap();
        // Run on to the program's start, so what the tape's loader writes into it isn't watched.
        machine.set_breakpoints([assembly.symbols["start"] as u16]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        machine.set_breakpoints([]);
        machine.carry_on();
        (machine, assembly.symbols)
    }

    const COUNTING: &str = "  org 32768\nstart: ld b,5\nloop: ld a,b\n  ld (count),a\n  ld a,(count)\n  ld hl,(word)\n  inc hl\nafter: ld (word),hl\n  djnz loop\ndone: jr done\ncount: db 0\nword: dw $12FE\n";

    fn resolved(id: usize, address: u32, access: crate::watchpoints::Access, bytes: u32, mask: u32, rule: crate::watchpoints::Rule) -> crate::watchpoints::Resolved {
        crate::watchpoints::Resolved { id, start: address, end: address + bytes - 1, access, bytes, mask, rule }
    }

    #[test]
    fn watchpoints_on_reads_writes_or_either() {
        use crate::watchpoints::{Access, Rule};
        let (mut machine, labels) = spectrum_running(COUNTING);
        let at = |name: &str| labels[name] as u16;
        // A read of count stops after the instruction that read it (LD A,(count)), not at the write before it.
        machine.set_watchpoints(vec![resolved(0, u32::from(at("count")), Access::Read, 1, 0xFF, Rule::Any)]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!(machine.stopped, Some(at("loop") + 1 + 3 + 3), "after LD A,(count)");
        let reason = machine.stop_reason.clone().unwrap();
        assert!(reason.contains("read of") && reason.contains("by the instruction at") && reason.contains("reading $05"), "{reason}");
        // The same place watched for writes: the first stop is the write before that read.
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_watchpoints(vec![resolved(0, u32::from(at("count")), Access::Write, 1, 0xFF, Rule::Any)]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!(machine.stopped, Some(at("loop") + 1 + 3), "after LD (count),A");
        assert!(machine.stop_reason.as_deref().is_some_and(|r| r.contains("write to") && r.contains("$00 becoming $05")), "{:?}", machine.stop_reason);
        // Either: the write, then (carrying on) the read.
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_watchpoints(vec![resolved(0, u32::from(at("count")), Access::Either, 1, 0xFF, Rule::Any)]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert!(machine.stop_reason.as_deref().is_some_and(|r| r.contains("write to")));
        machine.carry_on();
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert!(machine.stop_reason.as_deref().is_some_and(|r| r.contains("read of")), "{:?}", machine.stop_reason);
        assert_eq!(machine.stopped, Some(at("loop") + 1 + 3 + 3));
    }

    #[test]
    fn watchpoints_have_widths_masks_and_rules_for_the_value() {
        use crate::watchpoints::{Access, Rule};
        let (mut machine, labels) = spectrum_running(COUNTING);
        let word = u32::from(labels["word"] as u16);
        // A 16-bit write of word, as the Z80 keeps it (low byte first): $12FE becomes $12FF, then $1300.
        // Under the mask $FF00, only the second changes it.
        machine.set_watchpoints(vec![resolved(0, word, Access::Write, 2, 0xFF00, Rule::Changed)]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!(machine.stopped, Some(labels["after"] as u16 + 3));
        assert_eq!(machine.peek(word as u16), 0x00, "the second write: $1300");
        assert!(machine.stop_reason.as_deref().is_some_and(|r| r.contains("(16 bits)") && r.contains("$1200 becoming $1300")), "{:?}", machine.stop_reason);
        // Rises and falls, and equals, on the 8-bit count: 5, 4, 3 ... falls from the second write on.
        let (mut machine, labels) = spectrum_running(COUNTING);
        let count = u32::from(labels["count"] as u16);
        machine.set_watchpoints(vec![resolved(0, count, Access::Write, 1, 0xFF, Rule::Falls)]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert!(machine.stop_reason.as_deref().is_some_and(|r| r.contains("$05 becoming $04")), "{:?}", machine.stop_reason);
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_watchpoints(vec![resolved(0, count, Access::Write, 1, 0xFF, Rule::Equals(3))]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!(machine.peek(count as u16), 3);
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_watchpoints(vec![resolved(0, count, Access::Write, 1, 0xFF, Rule::Differs(5))]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!(machine.peek(count as u16), 4, "the first write, of 5, was passed by");
        // A watchpoint that is never met lets the program run on.
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_watchpoints(vec![resolved(0, count, Access::Write, 1, 0xFF, Rule::Rises)]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()), "the first write, 0 to 5, rises");
        machine.set_watchpoints(vec![resolved(0, count, Access::Write, 1, 0xFF, Rule::Equals(99))]);
        machine.carry_on();
        assert!(!run_until(&mut machine, 20, |m| m.stopped.is_some()));
    }

    #[test]
    fn breakpoints_stop_on_the_nth_time_every_nth_time_or_only_count() {
        use crate::watchpoints::HitRule;
        let (mut machine, labels) = spectrum_running(COUNTING);
        let at = |name: &str| labels[name] as u16;
        machine.set_breakpoints([at("loop")]);
        machine.set_hit_rules([(at("loop"), HitRule::Nth(3))].into());
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!((machine.registers().bc >> 8, machine.hit_counts().get(&at("loop")).copied()), (3, Some(3)), "B is 5, 4, 3 on the third arrival");
        assert_eq!(machine.stop_reason.as_deref(), Some("Stopped on its hit number 3"));
        // Every second time, with a condition that only B below 5 meets: B=3 is the second to count.
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_breakpoints([at("loop")]);
        machine.set_conditions([(at("loop"), "B < 5".to_string())].into(), None);
        machine.set_hit_rules([(at("loop"), HitRule::Every(2))].into());
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!(machine.registers().bc >> 8, 3);
        // Counting only: it never stops there, so it reaches the next breakpoint, after five arrivals.
        let (mut machine, _) = spectrum_running(COUNTING);
        machine.set_breakpoints([at("loop"), at("done")]);
        machine.set_hit_rules([(at("loop"), HitRule::Counter)].into());
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!((machine.stopped, machine.hit_counts().get(&at("loop")).copied()), (Some(at("done")), Some(5)));
        // The frame it is on, and the instructions since it last stopped.
        let (frames, instructions) = machine.debug_counts();
        assert!(frames >= 1 && instructions > 20, "{frames} {instructions}");
        machine.carry_on();
        assert_eq!(machine.debug_counts().1, 0, "counted afresh from each carrying on");
    }

    #[test]
    fn the_alternate_hl_is_read_and_saved_as_itself() {
        // rustzx-z80 0.16.0 read H'L' as HL, so snapshots handed to emulators lost what BASIC keeps there.
        let assembly = crate::asm::assemble(&crate::asm::z80::Z80, std::path::Path::new("t.asm"), "  org 32768\nstart: exx\n  ld hl,$1234\n  exx\n  ld hl,$5678\nloop: jr loop\n", &|_| Err(crate::i18n::tr("no").into()));
        let tape = crate::asm::output::spectrum_tape(&assembly, "t").unwrap();
        let run = Runnable { machine: Machine::Spectrum48, format: Format::Tap, name: "t.tap".into(), bytes: std::sync::Arc::new(tape) };
        let mut machine = BuiltIn::start(&run).unwrap();
        machine.set_breakpoints([0x8008]);
        assert!(run_until(&mut machine, 50 * 30, |m| m.stopped.is_some()));
        assert_eq!((machine.quick_registers().hl2, machine.quick_registers().hl), (0x1234, 0x5678));
        assert_eq!((machine.registers().hl2, machine.registers().hl), (0x1234, 0x5678), "in the snapshot too");
    }

    #[test]
    fn a_128k_program_stops_at_breakpoints_too() {
        let assembly = crate::asm::assemble(&crate::asm::z80::Z80, std::path::Path::new("t.asm"), "  device zxspectrum128\n  org 32768\nstart: ld a,7\n  ld bc,$1234\nloop: jr loop\n", &|_| Err(crate::i18n::tr("no").into()));
        assert!(assembly.ok(), "{:?}", assembly.problems);
        let tape = crate::asm::output::spectrum_tape(&assembly, "t").unwrap();
        let run = Runnable { machine: Machine::Spectrum128, format: Format::Tap, name: "t.tap".into(), bytes: std::sync::Arc::new(tape) };
        let mut machine = BuiltIn::start(&run).unwrap();
        machine.set_breakpoints([0x8002]);
        assert!(run_until(&mut machine, 50 * 60, |m| m.stopped.is_some()), "it stops");
        let r = machine.registers();
        assert_eq!((machine.stopped, r.pc, r.af >> 8), (Some(0x8002), 0x8002, 7));
        machine.step().unwrap();
        assert_eq!((machine.stopped, machine.registers().bc), (Some(0x8005), 0x1234));
        // Its snapshot, for an emulator, is a 128K one that starts there.
        let snapshot = BuiltIn::snapshot_at(&run, 0x8000).unwrap();
        assert_eq!(snapshot.len(), 131103);
        assert_eq!(u16::from_le_bytes([snapshot[27 + 3 * 16384], snapshot[28 + 3 * 16384]]), 0x8000);
    }

    #[test]
    fn memory_can_be_read_and_changed() {
        let mut machine = BuiltIn::start(&tape_of(&["10 STOP"])).unwrap();
        machine.frame().unwrap();
        machine.poke(0x8000, &[1, 2, 3]);
        assert_eq!((machine.peek(0x8000), machine.peek(0x8002)), (1, 3));
        let rom = machine.peek(0);
        machine.poke(0, &[rom ^ 0xFF]);
        assert_eq!(machine.peek(0), rom, "the ROM isn't written");
    }

    #[test]
    fn a_z80_snapshot_becomes_an_sna_of_the_same_machine() {
        // A version 1 snapshot, uncompressed: PC 0x8000, a JR to itself there.
        let mut z80 = vec![0u8; 30];
        z80[6] = 0x00;
        z80[7] = 0x80;
        z80[8] = 0x00;
        z80[9] = 0xFF;
        z80[12] = 2 << 1;
        let mut ram = vec![0u8; 0xC000];
        ram[0x4000] = 0x18;
        ram[0x4001] = 0xFE;
        z80.extend(ram);
        let sna = z80_to_sna(&z80).unwrap();
        assert_eq!(sna.len(), 49179);
        assert_eq!(sna[26], 2, "the border colour carries over");
        // PC is on the stack, just below where SP was.
        assert_eq!(&sna[27 + 0xFF00 - 2 - 0x4000..][..2], &[0x00, 0x80]);
        let run = Runnable { machine: Machine::Spectrum48, format: Format::Z80, name: "loop.z80".into(), bytes: Arc::new(z80) };
        let mut machine = BuiltIn::start(&run).unwrap();
        machine.frame().unwrap();
        assert_eq!(machine.peek(0x8000), 0x18);
    }

    #[test]
    fn compressed_z80_memory_is_expanded() {
        assert_eq!(decompress(&[1, 0xED, 0xED, 5, 9, 2], None).unwrap(), [1, 9, 9, 9, 9, 9, 2]);
        assert_eq!(decompress(&[1, 2, 0x00, 0xED, 0xED, 0x00], Some(100)).unwrap(), [1, 2], "the end marker ends it");
    }

    #[test]
    fn a_tzx_tape_keeps_its_standard_blocks() {
        let mut tzx = b"ZXTape!\x1A\x01\x14".to_vec();
        tzx.extend([0x30, 4, b'h', b'i', b'!', b'!']); // text, left out
        tzx.extend([0x10, 0xE8, 0x03, 3, 0, 0, 1, 2]); // a standard block of 3 bytes
        let tap = tzx_to_tap(&tzx).unwrap();
        assert_eq!(tap, [3, 0, 0, 1, 2]);
        assert!(tzx_to_tap(b"not a tape").is_err());
    }

    #[test]
    fn the_screen_reads_back_as_text() {
        let mut machine = BuiltIn::start(&tape_of(&["10 PRINT \"HELLO WORLD\"", "20 PRINT INVERSE 1; \"OK\""])).unwrap();
        run_until(&mut machine, 50, |m| on_screen(m, "OK"));
        let screen = machine.screen_text();
        assert!(screen.iter().any(|row| row == "HELLO WORLD"), "{screen:?}");
        assert!(screen.iter().any(|row| row == "OK"), "inverse text reads too");
    }

    #[test]
    fn the_sound_effects_designer_s_programs_are_heard() {
        // Its AY program on the 128 and its beeper program on the 48K, each with every preset, as F9 builds them.
        for (machine, sfx_machine) in [(Machine::Spectrum128, crate::sfx::Machine::Spectrum128), (Machine::Spectrum48, crate::sfx::Machine::Spectrum48Beeper)] {
            let effects = crate::sfx::Preset::ALL.iter().map(|&p| crate::sfx::Effect::from_shape(p.name(), sfx_machine, &crate::sfx::Shape::preset(p))).collect();
            let source = crate::sfx::Bank { machine: sfx_machine, effects }.source("sfx", true).unwrap();
            let assembly = crate::assemblers::assemble_own_at(crate::assemblers::Cpu::Z80, std::path::Path::new("sfx.asm"), &source, 0);
            assert!(assembly.ok(), "{:?}", assembly.problems.first());
            let tape = crate::asm::output::spectrum_tape(&assembly, "sfx").unwrap();
            let run = Runnable { machine, format: Format::Tap, name: "sfx.tap".into(), bytes: std::sync::Arc::new(tape) };
            let mut built = BuiltIn::start_inner(&run, Some(44100), None, TapeStart::default()).unwrap();
            // The 128 takes a while to load through its menu.
            run_until(&mut built, 800, |_| false);
            let mut quiet = BuiltIn::start_inner(&Runnable { machine, ..tape_of(&["10 PAUSE 0"]) }, Some(44100), None, TapeStart::default()).unwrap();
            run_until(&mut quiet, 800, |_| false);
            assert!(built.loudest > quiet.loudest * 3.0, "{machine:?}: heard {} against {} from a quiet program", built.loudest, quiet.loudest);
        }
    }

    #[test]
    fn a_beep_makes_sound() {
        let mut machine = BuiltIn::start_inner(&tape_of(&["10 BEEP 1,0", "20 GO TO 10"]), Some(44100), None, TapeStart::default()).unwrap();
        run_until(&mut machine, 50, |_| false);
        assert!(machine.loudest > 0.05, "the beeper was heard: {}", machine.loudest);
        let mut quiet = BuiltIn::start_inner(&tape_of(&["10 PAUSE 0"]), Some(44100), None, TapeStart::default()).unwrap();
        run_until(&mut quiet, 50, |_| false);
        assert!(quiet.loudest < machine.loudest, "and a program that makes none is quieter");
    }

    #[test]
    fn characters_are_typed_with_the_shifts_they_need() {
        assert_eq!(keys_for('a').map(|k| k.len()), Some(1));
        assert_eq!(keys_for('A').map(|k| k.len()), Some(2));
        assert!(matches!(keys_for('"').as_deref(), Some([ZXKey::SymShift, ZXKey::P])));
        assert!(keys_for('\u{e9}').is_none());
    }

    /// A tape block: its length, then flag, data and checksum.
    fn tape_block(flag: u8, data: &[u8]) -> Vec<u8> {
        let mut body = vec![flag];
        body.extend_from_slice(data);
        body.push(body.iter().fold(0, |a, b| a ^ b));
        let mut block = (body.len() as u16).to_le_bytes().to_vec();
        block.extend(body);
        block
    }

    /// A CODE file's header block: its name, length and address.
    fn code_header(name: &str, length: u16) -> Vec<u8> {
        let mut header = vec![3];
        header.extend(format!("{name:<10}").bytes());
        header.extend(length.to_le_bytes());
        header.extend(32768u16.to_le_bytes());
        header.extend(0u16.to_le_bytes());
        tape_block(0, &header)
    }

    /// Two CODE files with a headerless block between them: blocks 0 and 1, 2, then 3 and 4.
    fn three_file_tap() -> Vec<u8> {
        [code_header("ONE", 4), tape_block(255, &[1, 2, 3, 4]), tape_block(255, &[9, 9, 9]), code_header("TWO", 2), tape_block(255, &[5, 6])].concat()
    }

    fn tape_run(format: Format, bytes: Vec<u8>) -> Runnable {
        Runnable { machine: Machine::Spectrum48, format, name: "t.tap".into(), bytes: Arc::new(bytes) }
    }

    /// Played at the real speed, as the machine would: every block's pulses, whoever's loading them.
    const REAL_SPEED: TapeStart = TapeStart { usr0: false, real_speed: true };

    #[test]
    fn a_tape_playing_says_which_block_it_is_on_and_when_it_is_done() {
        let mut machine = BuiltIn::start_as(&tape_run(Format::Tap, three_file_tap()), REAL_SPEED).unwrap();
        assert!(machine.tape_spot().is_none_or(|s| s.block == 0), "starts at the first block, or before it");
        let mut seen: Vec<usize> = Vec::new();
        let mut last = None;
        for _ in 0..50 * 60 {
            machine.frame().unwrap();
            if let Some(spot) = machine.tape_spot() {
                if seen.last() != Some(&spot.block) {
                    seen.push(spot.block);
                }
                let done = spot.block == 4 && !spot.loading;
                last = Some(spot);
                if done {
                    break;
                }
            }
        }
        assert_eq!(seen, vec![0, 1, 2, 3, 4], "each block in turn, none skipped");
        assert_eq!(last.map(|s| (s.block, s.loading)), Some((4, false)), "the highlight stays on the last block once the tape has ended");
    }

    #[test]
    fn a_tape_the_machine_stops_loads_block_by_block_and_the_spot_goes_quiet() {
        let mut machine = BuiltIn::start(&tape_run(Format::Tap, three_file_tap())).unwrap();
        // Stopped, as OpticOS's is: the ROM's LOAD is given each block at once.
        machine.emulator.stop_tape();
        let mut loading_seen = false;
        for _ in 0..400 {
            machine.frame().unwrap();
            loading_seen |= machine.tape_spot().is_some_and(|s| s.block >= 1 && s.loading);
        }
        assert!(loading_seen, "a fast load counts as loading while its blocks come");
        let spot = machine.tape_spot().expect("blocks were taken");
        assert!(spot.block >= 1, "the header and its data were taken: block {}", spot.block);
        assert!(!spot.loading, "and a few seconds on, it's quiet");
    }

    #[test]
    fn a_tzx_tape_counts_only_its_data_blocks() {
        let tap = three_file_tap();
        // Blocks 0 and 1 as standard blocks, a pause and a text block, then the rest.
        let mut tzx = b"ZXTape!\x1A\x01\x0D".to_vec();
        let mut at = 0;
        let mut index = 0;
        while at < tap.len() {
            let length = usize::from(u16::from_le_bytes([tap[at], tap[at + 1]]));
            tzx.push(0x10);
            tzx.extend(1000u16.to_le_bytes());
            tzx.extend_from_slice(&tap[at..at + 2 + length]);
            at += 2 + length;
            index += 1;
            if index == 2 {
                tzx.extend([0x20, 0xE8, 0x03]);
                tzx.extend([0x30, 4]);
                tzx.extend(b"Side");
            }
        }
        let mut machine = BuiltIn::start_as(&tape_run(Format::Tzx, tzx), REAL_SPEED).unwrap();
        let mut seen: Vec<usize> = Vec::new();
        for _ in 0..50 * 60 {
            machine.frame().unwrap();
            if let Some(spot) = machine.tape_spot()
                && seen.last() != Some(&spot.block)
            {
                seen.push(spot.block);
            }
            if seen.len() == 5 {
                break;
            }
        }
        assert_eq!(seen, vec![0, 1, 2, 3, 4], "the pause and the text between files take no number");
    }

    /// Frames run until the tape's last block is done (or a minute of the machine's time has passed), with each
    /// frame's spot.
    fn spots_to_the_end(machine: &mut BuiltIn, last_block: usize) -> Vec<TapeSpot> {
        let mut spots = Vec::new();
        for _ in 0..50 * 60 {
            machine.frame().unwrap();
            let spot = machine.tape_spot();
            let done = spot.as_ref().is_some_and(|s| s.block == last_block && s.through >= 1.0);
            spots.extend(spot);
            if done {
                break;
            }
        }
        spots
    }

    #[test]
    fn the_roms_loads_are_taken_at_once_unless_the_tape_goes_at_the_real_speed() {
        let tape = || tape_run(Format::Tap, three_file_tap());
        let fast = spots_to_the_end(&mut BuiltIn::start(&tape()).unwrap(), 4);
        // LOAD "" looks through every block for a program, each taken whole as the ROM asks for it.
        assert!(fast.len() < 50, "the whole tape went in within a second: {} frames", fast.len());
        assert!(fast.last().is_some_and(|s| s.block == 4 && s.through == 1.0));
        let real = spots_to_the_end(&mut BuiltIn::start_as(&tape(), REAL_SPEED).unwrap(), 4);
        // As long as the tape takes to play from its first block: each block and the second's pause after it, at
        // 3.5 MHz and 69888 T-states a frame.
        let lengths = block_lengths(&three_file_tap());
        let t_states = lengths.iter().sum::<u64>() + 4 * 3_500_000;
        let frames = t_states as f64 / 69888.0;
        assert!((real.len() as f64 - frames).abs() < frames * 0.03, "{} frames, where the tape takes {frames:.0}", real.len());
    }

    #[test]
    fn the_loading_progress_rises_in_order_and_each_file_fills() {
        let mut machine = BuiltIn::start_as(&tape_run(Format::Tap, three_file_tap()), REAL_SPEED).unwrap();
        let spots = spots_to_the_end(&mut machine, 4);
        // The tape's files: ONE (blocks 0 and 1), the headerless block (2), TWO (3 and 4).
        let files = [(0, 1), (2, 2), (3, 4)];
        let mut before = (0.0f32, [0.0f32; 3]);
        let mut middles = 0;
        for spot in &spots {
            assert!((0.0..=1.0).contains(&spot.through), "{spot:?}");
            let place = spot.block as f32 + spot.through;
            assert!(place >= before.0, "the tape never goes back: {place} after {}", before.0);
            let progress = files.map(|(first, last)| spot.file_progress(first, last));
            for (file, now) in progress.iter().enumerate() {
                assert!(*now >= before.1[file], "file {file} went from {} to {now}", before.1[file]);
                assert!((0.0..=1.0).contains(now));
            }
            // A file is full before the next begins.
            for pair in progress.windows(2) {
                if pair[1] > 0.0 {
                    assert_eq!(pair[0], 1.0, "{progress:?}");
                }
            }
            middles += usize::from(progress.iter().any(|p| *p > 0.1 && *p < 0.9));
            before = (place, progress);
        }
        assert!(middles > 100, "the bars filled bit by bit, not all at once: {middles} frames part-way");
        assert_eq!(before.1, [1.0; 3], "every file is loaded at the end");
        // A header and its data are one file: the header's long pilot tone is a good part of it.
        let header = spots.iter().find(|s| s.block == 1).map(|s| s.file_progress(0, 1)).unwrap();
        assert!((0.3..0.9).contains(&header), "ONE was {header} loaded when its data began");
    }

    #[test]
    fn a_fast_loaded_tapes_files_show_full_at_once() {
        let mut machine = BuiltIn::start(&tape_run(Format::Tap, three_file_tap())).unwrap();
        let spot = spots_to_the_end(&mut machine, 4).pop().unwrap();
        assert_eq!([(0, 1), (2, 2), (3, 4)].map(|(first, last)| spot.file_progress(first, last)), [1.0; 3]);
        assert!(spot.loading, "just loaded");
        // The tape stays at its end, so where it got to still shows once it's quiet.
        run_until(&mut machine, 200, |_| false);
        assert_eq!(machine.tape_spot().map(|s| (s.block, s.loading)), Some((4, false)));
    }

    #[test]
    fn real_speed_can_be_turned_off_while_a_tape_loads() {
        let mut machine = BuiltIn::start_as(&tape_run(Format::Tap, three_file_tap()), REAL_SPEED).unwrap();
        run_until(&mut machine, 50, |_| false);
        assert!(machine.tape_spot().is_some_and(|s| s.block == 0 && s.through < 1.0), "playing the first header");
        machine.set_real_speed(false);
        assert!(!machine.tape_start().real_speed);
        // The ROM's next load is taken at once: the rest of the tape goes in within a few seconds.
        let rest = spots_to_the_end(&mut machine, 4);
        assert!(rest.len() < 50 * 8, "{} frames", rest.len());
    }

    #[test]
    fn a_tape_at_the_real_speed_is_heard_and_loading_fast_it_isnt() {
        // A program that waits quietly, and after it on the tape a block nobody asks for, which plays on.
        let run = tape_of(&["10 PAUSE 0"]);
        let mut tape = run.bytes.to_vec();
        tape.extend(tape_block(255, &[0x55; 400]));
        let run = Runnable { bytes: std::sync::Arc::new(tape), ..run };
        let mut heard = Vec::new();
        for start in [REAL_SPEED, TapeStart::default()] {
            let mut machine = BuiltIn::start_inner(&run, Some(44100), None, start).unwrap();
            run_until(&mut machine, 50 * 30, |m| m.tape_spot().is_some_and(|s| s.block == 2 && s.through > 0.05));
            assert!(machine.tape_spot().is_some_and(|s| s.block == 2 && s.loading), "{start:?}: the extra block plays");
            // Only the tape could be heard now: the program is waiting at PAUSE 0.
            machine.loudest = 0.0;
            run_until(&mut machine, 25, |_| false);
            heard.push(machine.loudest);
        }
        assert!(heard[0] > 0.03, "at the real speed the tape is heard: {heard:?}");
        assert!(heard[1] < 0.005, "loading fast it isn't: {heard:?}");
    }

    /// A BASIC program that writes 99 into bank 7 and 1 into bank 0, both at 0xC000, then copies what bank 7 has
    /// there to 32768 (below them both, where CLEAR has put the stack): 99 on a 128K whose paging works, 1 where it
    /// doesn't.
    fn paging_program() -> Runnable {
        tape_of(&["10 CLEAR 32767", "20 OUT 32765,23: POKE 49152,99: OUT 32765,16: POKE 49152,1: OUT 32765,23: POKE 32768,PEEK 49152: OUT 32765,16", "30 STOP"])
    }

    #[test]
    fn usr0_mode_runs_the_48ks_basic_with_the_128ks_memory() {
        // FLAGS (23611) has bit 4 set in 128 BASIC.
        let basic_128 = |m: &BuiltIn| m.peek(23611) & 0x10 != 0;
        let usr0 = TapeStart { usr0: true, real_speed: false };
        let mut machine = BuiltIn::start_as(&Runnable { machine: Machine::Spectrum128, ..paging_program() }, usr0).unwrap();
        assert!(machine.tape_start().usr0);
        run_until(&mut machine, 300, |m| m.peek(32768) == 99);
        assert_eq!(machine.peek(32768), 99, "the 128K's banks page in");
        assert!(!basic_128(&machine), "in the 48K's BASIC");
        // The plain 128K loads a program through its Tape Loader, into 128 BASIC (where paging under the
        // interpreter's feet isn't safe, so this one doesn't).
        let mut machine = BuiltIn::start(&Runnable { machine: Machine::Spectrum128, ..tape_of(&["10 POKE 32768,99", "20 STOP"]) }).unwrap();
        run_until(&mut machine, 300, |m| m.peek(32768) == 99);
        assert_eq!(machine.peek(32768), 99);
        assert!(basic_128(&machine), "in 128 BASIC");
        assert!(!machine.tape_start().usr0);
        // The 48K has no banks to page: 0xC000 is 0xC000.
        let mut machine = BuiltIn::start(&paging_program()).unwrap();
        run_until(&mut machine, 300, |m| m.peek(32768) == 1);
        assert_eq!(machine.peek(32768), 1);
        // USR 0 asked of a 48K means nothing.
        assert!(!BuiltIn::start_as(&paging_program(), usr0).unwrap().tape_start().usr0);
    }

    #[test]
    fn a_tapes_blocks_take_as_long_as_their_pulses() {
        // A header (flag 0): 8063 pilot pulses; data: 3223. Each 0 bit 1710 T-states, each 1 3420.
        let tap = [tape_block(0, &[0; 17]), tape_block(255, &[0xFF])].concat();
        let lengths = block_lengths(&tap);
        // Flag 0, seventeen 0s and the checksum 0: all 0 bits.
        assert_eq!(lengths[0], 8063 * 2168 + 667 + 735 + 19 * 8 * 1710);
        // Flag 255, one 255, and the checksum 255 ^ 255 = 0.
        assert_eq!(lengths[1], 3223 * 2168 + 667 + 735 + 16 * 3420 + 8 * 1710);
    }
}

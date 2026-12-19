//! Every example of How To Code for the BBC Micro and the Electron, assembled and run on the built-in machines. Acorn's
//! ROMs can't be here, so they run on an operating system of our own (test_mos.asm), which does what the published
//! guides say each call does.

use super::*;
use crate::acorn_common::Acorn;
use crate::bbc_machine::{Bbc, Load, Model, Roms};
use crate::electron_machine::Electron;
use std::collections::BTreeMap;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/howtocode-bbc/examples")
}

/// An example assembled: its program (or ROM) with its addresses, and its labels.
struct Built {
    bytes: Vec<u8>,
    load: u16,
    exec: u16,
    symbols: BTreeMap<String, i64>,
}

fn build_text(path: &Path, text: &str) -> Built {
    let assembly = crate::assemblers::assemble_own(crate::assemblers::Cpu::M6502, path, text).assembly;
    assert!(assembly.ok(), "{}: {:?}", path.display(), assembly.problems.iter().map(|p| (p.line + 1, &p.message)).collect::<Vec<_>>());
    let symbols = assembly.symbols.clone().into_iter().collect();
    if let Some(file) = assembly.beeb_files.first() {
        return Built { bytes: file.bytes.clone(), load: file.load as u16, exec: file.exec as u16, symbols };
    }
    let (low, high) = (assembly.lowest().unwrap(), assembly.highest().unwrap());
    Built { bytes: assembly.image(low, high), load: low as u16, exec: low as u16, symbols }
}

fn build(name: &str) -> Built {
    let path = folder().join(name);
    build_text(&path, &std::fs::read_to_string(&path).unwrap())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Bbc,
    Master,
    Electron,
}

/// The test's operating system for a machine, as a 16K ROM, with the characters' shapes and the keys' letters in it.
fn mos(kind: Kind) -> (Vec<u8>, u16) {
    let source = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/howtocode_bbc/test_mos.asm")).unwrap().replace("\r\n", "\n");
    let text = source.replace("\nELECTRON = 0\n", if kind == Kind::Electron { "\nELECTRON = 1\n" } else { "\nELECTRON = 0\n" }).replace("\nMASTER = 0\n", if kind == Kind::Master { "\nMASTER = 1\n" } else { "\nMASTER = 0\n" });
    let built = build_text(Path::new("test_mos.asm"), &text);
    let mut rom = vec![0; 0x4000];
    rom[..built.bytes.len()].copy_from_slice(&built.bytes);
    for c in 32u8..127 {
        let at = usize::from(c - 32) * 8;
        rom[at..at + 8].copy_from_slice(&crate::tracker::font8::glyph8(char::from(c)));
        if let Some(keys) = crate::bbc_keyboard::keys_for(char::from(c), true) {
            let table = if keys.len() > 1 { "key_shifted" } else { "key_plain" };
            rom[(built.symbols[table] - 0xC000) as usize + usize::from(keys.last().unwrap().0)] = c;
        }
    }
    for (key, c) in [(0x49, 13), (0x59, 127)] {
        rom[(built.symbols["key_plain"] - 0xC000) as usize + key] = c;
    }
    (rom, built.symbols["b19w"] as u16)
}

/// Whether the tests are to run on Acorn's own ROMs, from the folder `LIMONITER_ACORN_ROMS` names: run them all that way
/// with `LIMONITER_ACORN_ROMS=folder cargo test howtocode_bbc`. What can't be so (no DFS or Tube ROM, say) says so.
fn real() -> bool {
    std::env::var_os("LIMONITER_ACORN_ROMS").is_some()
}

/// A machine with Acorn's ROMs, where its operating system waits for the vertical sync, and its letters' shapes.
fn real_machine(kind: Kind) -> (Machine, u16, Vec<u8>) {
    use crate::acorn_roms::Part;
    use crate::bbc_machine::tests::real as rom;
    let (machine, bytes) = match kind {
        Kind::Electron => {
            let os = rom(Part::ElectronMos).expect("the Electron's ROM");
            let basic = if os.len() == 32768 { None } else { rom(Part::Basic) };
            (Machine::Electron(Box::new(Electron::new(os.clone(), basic, None))), os)
        }
        Kind::Bbc => {
            let os = rom(Part::BbcMos).expect("the BBC Micro's MOS");
            (Machine::Bbc(Box::new(Bbc::new(Model::B, &Roms::bbc(os.clone(), rom(Part::Basic).expect("BASIC"), rom(Part::BbcDfs)), None))), os)
        }
        Kind::Master => {
            let os = rom(Part::MasterMos).expect("the Master's MOS");
            let roms = Roms::master(os.clone(), rom(Part::MasterBasic), rom(Part::MasterTerminal), rom(Part::MasterDfs), rom(Part::MasterAdfs), rom(Part::MasterView));
            (Machine::Bbc(Box::new(Bbc::new(Model::Master, &roms, None))), os)
        }
    };
    // OSBYTE 19: CLI, SEI, CMP &240 (the count the vertical sync takes down), BEQ back.
    let at = bytes.windows(5).position(|w| w == [0x58, 0x78, 0xCD, 0x40, 0x02]).map_or(0, |at| at % 0x4000 + 0xC000);
    let a = bytes.windows(8).position(|w| w == [0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0]).expect("a letter A");
    (machine, at as u16, bytes[a - 33 * 8..a + 63 * 8].to_vec())
}

enum Machine {
    Bbc(Box<Bbc>),
    Electron(Box<Electron>),
}

/// An example running on a machine, with its labels.
struct Running {
    machine: Machine,
    kind: Kind,
    symbols: BTreeMap<String, i64>,
    /// Where the operating system waits for the vertical sync.
    wait: u16,
    /// The letters' shapes from a space on, when they're Acorn's.
    letters: Vec<u8>,
}

impl Running {
    /// The machine with nothing in it, at its prompt.
    fn bare(kind: Kind) -> Running {
        if real() {
            let (machine, wait, letters) = real_machine(kind);
            return Running { machine, kind, symbols: BTreeMap::new(), wait, letters };
        }
        let (rom, wait) = mos(kind);
        let machine = match kind {
            Kind::Electron => Machine::Electron(Box::new(Electron::new(rom, Some(vec![0; 16384]), None))),
            Kind::Bbc => Machine::Bbc(Box::new(Bbc::new(Model::B, &Roms::bbc(rom, vec![0; 16384], None), None))),
            Kind::Master => Machine::Bbc(Box::new(Bbc::new(Model::Master, &Roms::bbc(rom, vec![0; 16384], None), None))),
        };
        Running { machine, kind, symbols: BTreeMap::new(), wait, letters: Vec::new() }
    }

    fn run_built(&mut self, built: &Built) {
        let load = Load::Code { bytes: built.bytes.clone(), load: built.load, exec: built.exec };
        match &mut self.machine {
            Machine::Bbc(m) => m.load = load,
            Machine::Electron(m) => m.load = load,
        }
        self.symbols = built.symbols.clone();
        // CALL and the address are typed at the prompt.
        self.until(400, "the program is put in memory", |r| built.bytes.iter().enumerate().all(|(n, b)| r.peek(built.load + n as u16) == *b));
        while self.acorn().typing() {
            self.frames(1);
        }
        // Acorn's BASIC takes a moment to get from the last key to CALL's program.
        for _ in 0..if real() { 25 } else { 0 } {
            if !self.left() {
                break;
            }
            self.frames(1);
        }
    }

    fn start(kind: Kind, name: &str) -> Running {
        let mut running = Running::bare(kind);
        running.run_built(&build(name));
        running
    }

    fn acorn(&mut self) -> &mut dyn Acorn {
        match &mut self.machine {
            Machine::Bbc(m) => &mut **m,
            Machine::Electron(m) => &mut **m,
        }
    }

    fn bbc(&mut self) -> &mut Bbc {
        match &mut self.machine {
            Machine::Bbc(m) => m,
            Machine::Electron(_) => panic!("an Electron"),
        }
    }

    fn pc(&self) -> u16 {
        match &self.machine {
            Machine::Bbc(m) => m.cpu.pc,
            Machine::Electron(m) => m.cpu.pc,
        }
    }

    fn frames(&mut self, frames: usize) {
        for _ in 0..frames {
            self.acorn().frame().unwrap();
        }
    }

    /// Runs until the program is waiting for the next vertical sync, with a frame's drawing done: at least one
    /// frame's, if `next`.
    fn run_to_the_wait(&mut self, next: bool) {
        let wait = self.wait;
        let mut left = !next;
        for _ in 0..500_000 {
            let pc = self.pc();
            if left && (wait..wait + 5).contains(&pc) {
                return;
            }
            left |= pc < 0x8000;
            match &mut self.machine {
                Machine::Bbc(m) => m.instruction(false).unwrap(),
                Machine::Electron(m) => m.instruction(false).unwrap(),
            }
        }
        panic!("it never waits (at &{:04X})", self.pc());
    }

    fn until(&mut self, frames: usize, what: &str, done: impl Fn(&Running) -> bool) {
        for _ in 0..frames {
            if done(self) {
                return;
            }
            self.frames(1);
        }
        assert!(done(self), "not in {frames} frames: {what} (at &{:04X})", self.pc());
    }

    fn peek(&self, address: u16) -> u8 {
        match &self.machine {
            Machine::Bbc(m) => m.sys.ram[usize::from(address)],
            Machine::Electron(m) => m.sys.ram[usize::from(address)],
        }
    }

    /// The screen's mode, from the operating system's variables.
    fn mode(&self) -> u8 {
        self.peek(if real() { 0x355 } else { 0x27F })
    }

    fn poke(&mut self, address: u16, value: u8) {
        match &mut self.machine {
            Machine::Bbc(m) => m.sys.ram[usize::from(address)] = value,
            Machine::Electron(m) => m.sys.ram[usize::from(address)] = value,
        }
    }

    fn label(&self, label: &str) -> u16 {
        *self.symbols.get(label).unwrap_or_else(|| panic!("no label {label}")) as u16
    }

    fn at(&self, label: &str, n: u16) -> u8 {
        self.peek(self.label(label) + n)
    }

    fn key(&mut self, key: eframe::egui::Key, down: bool) {
        self.acorn().pc_key(key, down);
    }

    /// The program's been left for the test MOS's prompt.
    fn left(&self) -> bool {
        let at = self.pc();
        // (BASIC's prompt is in its ROM; the test's is in its operating system.)
        !(0x1900..if real() { 0x8000 } else { 0xC000 }).contains(&at)
    }

    fn escape(&mut self) {
        self.key(eframe::egui::Key::Escape, true);
        self.frames(3);
        self.key(eframe::egui::Key::Escape, false);
        self.frames(20);
        assert!(self.left(), "ESCAPE ends it: at &{:04X}", self.pc());
        assert_eq!(self.peek(0xFF) & 0x80, 0, "and it was acknowledged");
        // The prompt still works: the vectors and the stack are as they were.
        self.acorn().type_text("*HELP\r");
        self.frames(60);
        let text = self.text().join("\n");
        assert!(text.to_uppercase().contains(if real() { "OS " } else { "TEST OS" }), "{text}");
    }

    /// The letters on the screen, read back from the picture's memory by their shapes.
    fn text(&mut self) -> Vec<String> {
        // Where the test's operating system keeps them, and Acorn's.
        let (start, page) = if real() { (0x350, 0x34E) } else { (0x265, 0x264) };
        let (mode, start, himem) = (self.mode(), u16::from_le_bytes([self.peek(start), self.peek(start + 1)]), u16::from(self.peek(page)) << 8);
        let size = 0x8000 - himem;
        let (columns, rows, each) = [(80, 32, 1), (40, 32, 2), (20, 32, 4), (80, 25, 1), (40, 32, 1), (20, 32, 2), (40, 25, 1), (40, 25, 0)][usize::from(mode)];
        let wrapped = |at: u32| if at >= 0x8000 { (at - u32::from(size)) as u16 } else { at as u16 };
        let mut out = Vec::new();
        for row in 0..rows {
            let mut line = String::new();
            for column in 0..columns {
                if each == 0 {
                    let c = self.peek(wrapped(u32::from(start) + row * 40 + column)) & 0x7F;
                    line.push(if c < 32 { ' ' } else { char::from(c) });
                    continue;
                }
                let cell: u32 = u32::from(start) + (row * columns + column) * 8 * each;
                let byte = |part: u32, y: u32| self.peek(wrapped(cell + part * 8 + y));
                // The top left point of a letter is never lit, so a point is lit if it's unlike that.
                let point = |x: u32, y: u32| match each {
                    1 => byte(0, y) >> (7 - x) & 1,
                    2 => byte(x / 4, y) >> (3 - x % 4) & 0x11,
                    _ => byte(x / 2, y) >> (1 - x % 2) & 0x55,
                };
                let back = point(7, 7);
                let shape: [u8; 8] = std::array::from_fn(|y| (0..8).fold(0, |b, x| b << 1 | u8::from(point(x, y as u32) != back)));
                let of = |c: u8| if self.letters.is_empty() { crate::tracker::font8::glyph8(char::from(c)) } else { self.letters[usize::from(c - 32) * 8..][..8].try_into().unwrap() };
                line.push((32u8..if self.letters.is_empty() { 96 } else { 127 }).find(|c| of(*c) == shape).map_or('?', char::from));
            }
            out.push(line.trim_end().to_string());
        }
        out
    }

    fn picture(&mut self) -> Picture {
        // On the Electron the ULA's picture is drawn at 64, 16. On the BBC Micro the built-in one's character is half
        // a microsecond later in the modes whose 6845 runs at 1 MHz (4 to 6).
        let left = match self.kind {
            Kind::Electron => 64,
            _ if self.mode() & 7 < 4 => 80,
            _ => 88,
        };
        let (width, height, pixels) = self.acorn().picture();
        Picture { width, height, pixels: pixels.to_vec(), left, top: if self.kind == Kind::Electron { 16 } else { 8 } }
    }
}

struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    /// Where the screen's top left corner is in it.
    left: usize,
    top: usize,
}

impl Picture {
    /// The colour, 0 to 7, at a place on the screen, which is 640 by 256 whatever the mode.
    fn colour(&self, x: usize, y: usize) -> u8 {
        let at = ((self.top + y) * self.width + self.left + x) * 4;
        (0..3).fold(0, |colour, gun| colour | u8::from(self.pixels[at + gun] > 127) << gun)
    }

    /// How many of the picture's dots aren't black, the borders' too.
    fn lit(&self) -> usize {
        self.pixels.chunks(4).filter(|p| p[..3].iter().any(|v| *v > 127)).count()
    }

    fn ppm(&self, file: &str) {
        let mut out = format!("P6 {} {} 255\n", self.width, self.height).into_bytes();
        out.extend(self.pixels.chunks(4).flat_map(|p| p[..3].to_vec()));
        std::fs::write(file, out).unwrap();
    }
}

/// Tries an example, for writing the guide. HTCBBC is the machine (bbc, master, electron) and the example's name,
/// then words: a number runs that many frames, +Name presses a key (egui's name) and -Name lets it go, ?label shows
/// its byte, text shows the letters on the screen, shot:FILE writes the picture.
#[test]
#[ignore]
fn try_an_example() {
    let asked = std::env::var("HTCBBC").unwrap();
    for asked in asked.split(';') {
        let mut words = asked.split_whitespace();
        let kind = match words.next().unwrap() {
            "electron" => Kind::Electron,
            "master" => Kind::Master,
            _ => Kind::Bbc,
        };
        let name = words.next().unwrap();
        let mut running = if name == "nothing" { Running::bare(kind) } else { Running::start(kind, name) };
        for word in words {
            if let Ok(frames) = word.parse::<usize>() {
                running.frames(frames);
            } else if let Some(file) = word.strip_prefix("shot:") {
                running.picture().ppm(file);
            } else if let Some(key) = word.strip_prefix('+') {
                running.key(eframe::egui::Key::from_name(key).unwrap(), true);
            } else if let Some(key) = word.strip_prefix('-') {
                running.key(eframe::egui::Key::from_name(key).unwrap(), false);
            } else if let Some(label) = word.strip_prefix('?') {
                eprintln!("  {label} = {:02X}", running.at(label, 0));
            } else if let Some(text) = word.strip_prefix("type:") {
                running.acorn().type_text(&text.replace('_', " ").replace('~', "\r"));
            } else if word == "text" {
                eprintln!("{name} on {kind:?}, at &{:04X}:\n{}", running.pc(), running.text().join("\n"));
            }
        }
    }
}

const ALL: [Kind; 3] = [Kind::Bbc, Kind::Electron, Kind::Master];
const BBCS: [Kind; 2] = [Kind::Bbc, Kind::Master];

fn examples() -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".asm") && n != "acorn.asm").collect();
    found.sort();
    found
}

#[test]
fn the_guide_is_in_the_program_and_unpacks() {
    assert!(files().iter().any(|(name, _)| *name == "README.md"));
    let folder = std::env::temp_dir().join(format!("limoniter-htcbbc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    crate::howtocode::unpack_files_to(files(), &folder).unwrap();
    assert!(folder.join("04-the-mos.md").is_file());
    let project = folder.join("mine");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("startup_demo.asm"), "my own").unwrap();
    assert!(copy_examples(&project).unwrap() > 15);
    assert_eq!(std::fs::read_to_string(project.join("startup_demo.asm")).unwrap(), "my own");
    assert!(project.join("acorn.asm").is_file());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_guide_links_to_files_that_are_there() {
    crate::howtocode::check_links(files());
}

/// The game in one file includes nothing, and makes the same program as it does with its include.
#[test]
fn the_single_file_game_needs_nothing_beside_it() {
    let single = single_file_game();
    assert!(!single.lines().any(|line| line.trim_start().starts_with("INCLUDE")), "no include left");
    let alone = std::env::temp_dir().join(format!("limoniter-bbcsingle-{}", std::process::id())).join("game.asm");
    assert_eq!(build_text(&alone, &single).bytes, build("ch19_game.asm").bytes);
    assert_eq!(crate::asm::output::Micro6502::said_in(single.lines()), Some(crate::asm::output::Micro6502::Bbc));
    assert!(crate::asm::beeb::looks_like(Path::new("game.asm"), &single));
}

/// F9 makes a disc of each (and a ROM image of the ROM), with the program on it where it says it goes.
#[test]
fn f9_makes_a_disc_of_every_example() {
    use crate::asm::output::Micro6502;
    use crate::running::Format;
    assert!(examples().len() >= 19);
    for name in examples() {
        let path = folder().join(&name);
        let text = std::fs::read_to_string(&path).unwrap();
        let assembled = crate::assemblers::assemble_own(crate::assemblers::Cpu::M6502, &path, &text);
        let micro = crate::app::asm_host::Micro { said: Micro6502::said_in(text.lines()), asked: None };
        let run = crate::app::asm_host::runnable_from(crate::assemblers::Cpu::M6502, &assembled, "demo", micro).unwrap_or_else(|problem| panic!("{name}: {problem}"));
        let built = build(&name);
        if name == "ch14_rom.asm" {
            assert_eq!(run.format, Format::Rom);
            assert_eq!(crate::sideways_rom::problems(&run.bytes), Vec::<String>::new());
            continue;
        }
        assert_eq!(run.format, Format::Ssd, "{name}");
        let file = crate::bbc_disc::what_to_run(&crate::bbc_disc::Image::new(run.bytes.to_vec(), false)).unwrap();
        assert_eq!(file.bytes, built.bytes, "{name}");
        let tube = name == "ch15_tube.asm";
        assert_eq!((file.load as u16, file.exec as u16), if tube { (0x0800, 0x0800) } else { (0x1900, 0x1900) }, "{name}");
        // The top bytes say whose memory it's for.
        assert_eq!(file.load >> 16 == 0, tube, "{name}: {:X}", file.load);
    }
}

#[test]
fn the_startup_draws_its_bands_and_leaves_at_a_key() {
    for kind in ALL {
        let mut running = Running::start(kind, "startup_demo.asm");
        running.frames(20);
        let picture = running.picture();
        for y in 0..160 {
            let want = match y / 8 {
                4 | 5 => 1,
                8 | 9 => 3,
                12 | 13 => 7,
                _ => 0,
            };
            assert!((0..640).all(|x| picture.colour(x, y) == want), "{kind:?}, line {y}");
        }
        assert_eq!(running.text()[20], "    HELLO ACORN!");
        running.key(eframe::egui::Key::A, true);
        running.frames(4);
        running.key(eframe::egui::Key::A, false);
        running.frames(4);
        assert!(running.left());
        assert_eq!(running.mode(), if kind == Kind::Electron { 6 } else { 7 });
    }
}

#[test]
fn the_machine_says_which_it_is() {
    for (kind, name, himem) in [(Kind::Bbc, "BBC MICRO", "7C00"), (Kind::Master, "BBC MASTER", "7C00"), (Kind::Electron, "ELECTRON", "6000")] {
        let mut running = Running::start(kind, "ch03_machine.asm");
        running.frames(10);
        // The test's letters have no small ones, nor an & of their own.
        let text: Vec<String> = running.text().iter().map(|line| line.to_uppercase().replace('"', "&")).collect();
        let at = text.iter().position(|line| line == name).unwrap_or_else(|| panic!("{text:?}"));
        // The test's says what a disc system would have it say; with the real ROMs and none, a tape's.
        assert!(text[at + 1] == "PROGRAMS START AT &1900" || real() && text[at + 1] == "PROGRAMS START AT &0E00", "{}", text[at + 1]);
        assert_eq!(text[at + 2], format!("THE SCREEN IS AT &{himem}"));
        assert_eq!(text[at + 3], "SECOND PROCESSOR: 00");
    }
}

#[test]
fn the_event_counts_seconds_and_puts_the_vector_back() {
    for kind in ALL {
        let mut untouched = Running::bare(kind);
        untouched.frames(60);
        let before = [untouched.peek(0x220), untouched.peek(0x221)];
        let mut running = Running::start(kind, "ch04_event.asm");
        running.until(60, "the first second", |r| r.at("second", 0) == 1);
        running.frames(250);
        assert_eq!(running.at("second", 0), 6, "{kind:?}");
        assert!(running.text().iter().any(|line| line.starts_with("012345")));
        assert_ne!([running.peek(0x220), running.peek(0x221)], before);
        running.escape();
        assert_eq!([running.peek(0x220), running.peek(0x221)], before);
        let stopped = running.at("frames", 0);
        running.frames(5);
        assert_eq!(running.at("frames", 0), stopped);
    }
}

#[test]
fn the_plotter_puts_every_point_where_its_sum_says() {
    for kind in ALL {
        let mut running = Running::start(kind, "ch05_plot.asm");
        running.frames(30);
        let picture = running.picture();
        for x in 0..160 {
            let y = (128.0 - 100.0 * (x as f64 * std::f64::consts::PI / 80.0).sin() + 0.5).floor() as usize;
            for line in 0..256 {
                // The cursor is still there, blinking on the first character's last line.
                if line == 7 && x < 8 {
                    continue;
                }
                let want = if line == y { 3 } else { 0 };
                assert!((x * 4..x * 4 + 4).all(|dot| picture.colour(dot, line) == want), "{kind:?}: {x}, {line}");
            }
        }
    }
}

#[test]
fn the_narrow_screen_is_512_dots_in_the_middle_from_4000() {
    for kind in BBCS {
        let mut running = Running::start(kind, "ch06_screen.asm");
        running.frames(10);
        let picture = running.picture();
        for y in 0..256 {
            let want = [0, 4, 6, 7][y / 8 % 4];
            for x in 0..640 {
                let want = if (64..576).contains(&x) { want } else { 0 };
                assert_eq!(picture.colour(x, y), want, "{kind:?}: {x}, {y}");
            }
        }
        assert!((0x4000..0x8000u32).all(|at| running.peek(at as u16) == [0, 0x0F, 0xF0, 0xFF][(at >> 9 & 3) as usize]));
    }
}

#[test]
fn the_hills_go_past_a_character_a_frame() {
    for kind in BBCS {
        let mut running = Running::start(kind, "ch07_sideways.asm");
        running.frames(60);
        let hill = |n: i64| {
            let n = n.rem_euclid(256) as f64 * std::f64::consts::PI;
            (160.0 + 40.0 * (n / 64.0).sin() + 20.0 * (n / 16.0).sin()) as usize
        };
        // Round the whole of the screen's memory, more than once.
        for _ in 0..30 {
            running.frames(50);
            let picture = running.picture();
            let place = i64::from(running.at("place", 0));
            let fits = |last: i64| {
                (0..40).all(|column| {
                    let top = hill(last - 39 + column as i64);
                    (0..256).all(|y| (0..16).step_by(5).all(|x| picture.colour(column * 16 + x, y) == if y < top { 4 } else { 2 }))
                })
            };
            // The picture seen is this frame's or the one before.
            assert!(fits(place - 1) || fits(place - 2), "{kind:?}, at {place}");
        }
        running.escape();
    }
}

#[test]
fn the_rows_go_up_one_at_a_time_on_both_machines() {
    for kind in ALL {
        let mut running = Running::start(kind, "ch07_updown.asm");
        assert_eq!({ running.frames(200); running.at("electron", 0) }, u8::from(kind == Kind::Electron));
        let rows = |running: &mut Running| -> Vec<u8> {
            let picture = running.picture();
            (0..32).map(|row| {
                // The pattern's byte, from the first character of the row, the same in all forty.
                let byte = |column: usize, y: usize| (0..8).fold(0u8, |b, x| b << 1 | u8::from(picture.colour(column * 16 + x * 2, y) != 0));
                let first = byte(0, row * 8);
                assert!((0..40).all(|c| (0..8).all(|y| byte(c, row * 8 + y) == first)), "{kind:?}, row {row}");
                first
            }).collect()
        };
        let before = rows(&mut running);
        // &00, &18, &7E, &18, and round again.
        assert!(before.windows(3).all(|w| (w[1] == 0x18) != (w[0] == 0x18) && (w[1] != 0x18 || w[0] != w[2])), "{before:02X?}");
        running.frames(5);
        let after = rows(&mut running);
        assert_eq!(after[..31], before[1..], "up one row in five frames");
        running.frames(400);
        rows(&mut running);
        running.escape();
    }
}

#[test]
fn the_ball_moves_a_point_at_a_time_and_leaves_nothing_behind() {
    let shape = [0x3Cu8, 0x7E, 0xFF, 0xFF, 0xFF, 0xFF, 0x7E, 0x3C];
    for kind in ALL {
        let mut running = Running::start(kind, "ch08_ball.asm");
        running.frames(10);
        running.run_to_the_wait(false);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..700 {
            let was = (running.at("x_pos", 0), running.at("y_pos", 0));
            running.run_to_the_wait(true);
            let is = (running.at("x_pos", 0), running.at("y_pos", 0));
            assert!(was.0.abs_diff(is.0) == 1 && was.1.abs_diff(is.1) == 1, "{kind:?}: {was:?} to {is:?}");
            let is = (usize::from(is.0), usize::from(is.1));
            seen.insert(is.0 % 4);
            let mut want = vec![0u8; 0x2800];
            for (y, bits) in shape.iter().enumerate() {
                for x in (0..8).filter(|x| bits & 0x80 >> x != 0) {
                    let (x, y) = (is.0 + x, is.1 + y);
                    want[y / 8 * 320 + x / 4 * 8 + y % 8] |= 0x88 >> (x % 4);
                }
            }
            let have: Vec<u8> = (0x5800..0x8000u32).map(|at| running.peek(at as u16)).collect();
            assert!(have == want, "{kind:?}: at {is:?}");
        }
        assert_eq!(seen.len(), 4, "it's been at each of a byte's points");
        running.escape();
    }
}

#[test]
fn the_mode_7_page_is_laid_out_and_its_bar_grows() {
    for kind in BBCS {
        let mut running = Running::start(kind, "ch09_mode7.asm");
        running.frames(10);
        let row = |running: &Running, row: u16| -> Vec<u8> { (0..40).map(|c| running.peek(0x7C00 + row * 40 + c)).collect() };
        assert_eq!(row(&running, 1), row(&running, 2), "double height is the same on two rows");
        assert_eq!(&row(&running, 1)[10..23], b"\x8D\x83HOW TO CODE");
        assert_eq!(&row(&running, 4)[..3], &[132, 157, 135]);
        let picture = running.label("picture");
        for n in 0..3u16 {
            assert_eq!(running.peek(0x7C00 + (8 + n) * 40 + 13), 150);
            assert!((0..12).all(|c| running.peek(0x7C00 + (8 + n) * 40 + 14 + c) == running.peek(picture + n * 12 + c)));
        }
        let bar = |running: &Running| row(running, 20)[1..].iter().filter(|b| **b == 255).count();
        let before = bar(&running);
        running.frames(30);
        assert!((before + 9..=before + 11).contains(&bar(&running)), "a block every three frames");
        // The bar empties when it's full, and starts again: the codes before it stay.
        running.frames(120);
        assert_eq!(row(&running, 20)[0], 145);
        running.escape();
    }
}

#[test]
fn the_block_goes_where_the_keys_say_and_stops_at_the_edges() {
    use eframe::egui::Key as K;
    for kind in ALL {
        let mut running = Running::start(kind, "ch10_keys.asm");
        running.frames(10);
        let place = |r: &Running| (r.at("column", 0), r.at("row", 0));
        assert_eq!(place(&running), (10, 16));
        // On the BBC Micro : is right of ;, where a PC has its quote.
        for (keys, want) in [(&[K::Z][..], (0, 16)), (&[K::X], (19, 16)), (&[K::Quote], (19, 0)), (&[K::Slash], (19, 30)), (&[K::ArrowLeft, K::ArrowUp], (0, 0)), (&[K::ArrowRight, K::ArrowDown], (19, 30))] {
            for key in keys {
                running.key(*key, true);
            }
            running.frames(90);
            for key in keys {
                running.key(*key, false);
            }
            running.frames(6);
            assert_eq!(place(&running), want, "{kind:?}, {keys:?}");
        }
        assert_eq!(running.picture().lit() / 4, [0xFFu8, 0x81, 0xBD, 0xA5, 0xA5, 0xBD, 0x81, 0xFF].iter().map(|b| b.count_ones() as usize).sum::<usize>(), "one block, and no trail");
        running.escape();
    }
}

#[test]
fn the_joystick_moves_the_pointer() {
    for kind in BBCS {
        let mut running = Running::start(kind, "ch10_joystick.asm");
        let place = |r: &Running| (r.at("column", 0), r.at("row", 0));
        running.frames(20);
        let (column, row) = place(&running);
        assert!((14..=17).contains(&column) && (14..=17).contains(&row), "in the middle: {column}, {row}");
        for (way, want) in [("left", (0, row)), ("right", (18, row)), ("up", (column, 0)), ("down", (column, 31))] {
            running.acorn().joystick(way, true);
            running.frames(20);
            assert_eq!(place(&running), want, "{way}");
            running.acorn().joystick(way, false);
            running.frames(20);
        }
        running.frames(5);
        assert_eq!(running.at("fire", 0), 0);
        running.acorn().joystick("fire", true);
        running.frames(5);
        assert_eq!(running.at("fire", 0), 1);
        running.acorn().joystick("fire", false);
        running.frames(5);
        running.escape();
    }
}

/// How strong a pitch is in some sound, and how strong the sound is altogether.
fn strength(heard: &[f32], pitch: f64) -> f64 {
    let mean = heard.iter().map(|v| f64::from(*v)).sum::<f64>() / heard.len() as f64;
    let (mut a, mut b) = (0.0, 0.0);
    for (n, v) in heard.iter().enumerate() {
        let turn = n as f64 * pitch * std::f64::consts::TAU / 44_100.0;
        a += (f64::from(*v) - mean) * turn.cos();
        b += (f64::from(*v) - mean) * turn.sin();
    }
    (a * a + b * b).sqrt() / heard.len() as f64
}

fn loud(heard: &[f32]) -> f64 {
    let mean = heard.iter().map(|v| f64::from(*v)).sum::<f64>() / heard.len() as f64;
    (heard.iter().map(|v| (f64::from(*v) - mean).powi(2)).sum::<f64>() / heard.len() as f64).sqrt()
}

impl Running {
    /// What's heard in the next frames.
    fn hear(&mut self, frames: usize) -> Vec<f32> {
        let before = self.heard().len();
        self.frames(frames);
        self.heard()[before..].to_vec()
    }

    fn heard(&self) -> &[f32] {
        match &self.machine {
            Machine::Bbc(m) => &m.heard,
            Machine::Electron(m) => &m.heard,
        }
    }
}

#[test]
fn the_tune_plays_its_notes_after_the_program_has_gone() {
    for kind in ALL {
        let built = build("ch11_sound.asm");
        let mut running = Running::bare(kind);
        running.run_built(&built);
        // The envelope's 14 bytes got to the MOS as they're documented: 1 to 4, steps, sections and loudnesses in range.
        let bell: Vec<u8> = (0..14).map(|n| running.at("bell", n)).collect();
        // Acorn's keeps them from &8C0, without the number.
        let kept: Vec<u8> = if real() { (0..14).map(|n| if n == 0 { bell[0] } else { running.peek(0x08C0 + (u16::from(bell[0]) - 1) * 16 + n - 1) }).collect() } else { (0..14).map(|n| running.peek(0x0810 + n)).collect() };
        assert_eq!(kept, bell);
        assert!((1..=4).contains(&bell[0]) && (1..=127).contains(&bell[1]) && bell[12] <= 126 && bell[13] <= 126);
        // Its notes: C E G C G E C, each as long as it says. Listen in the middle of each.
        let frequency = |pitch: u8| 440.0 * 2f64.powf((f64::from(pitch) - 88.0) / 48.0);
        let notes: Vec<(u8, u8)> = (0..7).map(|n| (running.at("pitches", n), running.at("lengths", n))).collect();
        let total: usize = notes.iter().map(|(_, length)| usize::from(*length) * 5 / 2).sum();
        running.frames(total + 10);
        // Which of the notes is the strongest, every other frame from the start, as runs of the same one.
        let mut pitches: Vec<u8> = notes.iter().map(|(pitch, _)| *pitch).collect();
        pitches.sort_unstable();
        pitches.dedup();
        let mut runs: Vec<(u8, usize)> = Vec::new();
        for heard in running.heard().chunks(1764).filter(|heard| loud(heard) > 0.02) {
            let pitch = *pitches.iter().max_by(|a, b| strength(heard, frequency(**a)).total_cmp(&strength(heard, frequency(**b)))).unwrap();
            match runs.last_mut() {
                Some((last, frames)) if *last == pitch => *frames += 2,
                _ => runs.push((pitch, 2)),
            }
        }
        assert_eq!(runs.iter().map(|(pitch, _)| *pitch).collect::<Vec<_>>(), notes.iter().map(|(pitch, _)| *pitch).collect::<Vec<_>>(), "{kind:?}: {runs:?}");
        // (The real ones beep as they're switched on, at about the first note's pitch, so that one isn't measured.)
        for ((_, frames), (_, length)) in runs.iter().zip(&notes).skip(usize::from(real())) {
            // (Acorn's plays the envelope, so a long note fades below what's counted as heard.)
            let wanted = usize::from(*length) * 5 / 2;
            assert!(if real() { (wanted / 2..=wanted + 4).contains(frames) } else { frames.abs_diff(wanted) <= 4 }, "{kind:?}: {runs:?} for {notes:?}");
        }
        running.frames(40);
        assert!(running.left());
        assert!(loud(&running.hear(10)) < 0.001, "{kind:?}: quiet again, {}", loud(&running.hear(10)));
    }
}

#[test]
fn the_siren_goes_down_as_its_period_goes_up_and_stops() {
    for kind in BBCS {
        let mut running = Running::start(kind, "ch11_chip.asm");
        let mut last = f64::MAX;
        for _ in 0..4 {
            // (Sooner with the real ones, as some of it has gone by when the test starts to listen.)
            running.frames(if real() { 12 } else { 20 });
            let period = || f64::from(u16::from_le_bytes([running.at("period", 0), running.at("period", 1)]));
            let pitch = 125_000.0 / period();
            assert!(pitch < last);
            last = pitch;
            let heard = running.hear(1);
            assert!(strength(&heard, pitch) > strength(&heard, pitch * 1.37) * if real() { 1.5 } else { 3.0 }, "{pitch} Hz");
        }
        running.until(120, "it ends", Running::left);
        running.frames(30);
        assert!(loud(&running.hear(10)) < 0.001, "quiet again, {}", loud(&running.hear(10)));
    }
}

#[test]
fn the_background_changes_at_line_128_every_frame() {
    for kind in BBCS {
        let mut running = Running::start(kind, "ch12_split.asm");
        running.frames(20);
        // The MOS's timer goes right round the frame, 32 microseconds later in each, in 312 of them.
        for _ in 0..400 {
            running.frames(1);
            let picture = running.picture();
            for y in 0..256 {
                let want = if y < 128 { 1 } else { 4 };
                // The text is in columns 4 to 11; either side of it there's only the background.
                assert!((0..128).chain(400..640).all(|x| picture.colour(x, y) == want), "{kind:?}: line {y}");
            }
        }
        running.escape();
        assert_eq!(running.bbc().sys.user_via.read(0x0E) & 0x40, 0, "the timer's interrupt is off");
        assert_ne!(running.bbc().sys.sys_via.read(0x0E) & 0x40, 0, "and the MOS's is on");
    }
}

#[test]
fn the_count_is_kept_in_a_file_and_its_absence_is_no_trouble() {
    // With the real ROMs it's on a real disc, on the Master, whose MOS has the DFS in it.
    for kind in if real() { vec![Kind::Master] } else { ALL.to_vec() } {
        let built = build("ch13_save.asm");
        let mut running = Running::bare(kind);
        if real() {
            running.bbc().insert_disc(crate::bbc_disc::Image::new(crate::running::bbc_disc("other", &[0x0D, 0xFF]), false));
        }
        running.run_built(&built);
        for run in 1..=3 {
            if run > 1 {
                // It's still there in memory, with what it left in its variables.
                let number = running.label("number");
                running.poke(number, 0);
                running.acorn().type_text("CALL &1900\r");
                running.frames(60);
            }
            running.frames(10);
            assert!(running.left());
            assert_eq!(running.at("count", 0), run, "{kind:?}");
            let text = running.text();
            assert!(text.iter().any(|line| *line == run.to_string()), "{text:?}");
            // The first time there's no file, which is error &D6 (214).
            assert_eq!(running.at("number", 0), if run == 1 { 0xD6 } else { 0 });
            if real() {
                let image = crate::bbc_disc::Image::new(running.bbc().disc_bytes().unwrap(), false);
                let (_, files) = crate::bbc_disc::catalogue(&image).unwrap();
                assert!(files.iter().any(|f| f.name.ends_with("COUNT")), "{:?}", files.iter().map(|f| &f.name).collect::<Vec<_>>());
            } else {
                assert_eq!(&(0..6).map(|n| running.peek(0x6000 + n)).collect::<Vec<u8>>(), b"COUNT\r");
                assert_eq!(running.peek(0x6020), run, "what was saved");
            }
            // Errors go where they did, and the stack's no shorter.
            assert_eq!([running.peek(0x202), running.peek(0x203)], [running.at("old", 0), running.at("old", 1)]);
        }
        running.escape_not_needed();
    }
}

impl Running {
    /// The prompt works after a program that ends by itself.
    fn escape_not_needed(&mut self) {
        self.acorn().type_text("*HELP\r");
        self.frames(60);
        assert!(self.text().join("\n").to_uppercase().contains(if real() { "OS " } else { "TEST OS" }));
    }
}

/// Acorn's filing systems, asked last for a command nobody knows, look for a file of that name and have their own words
/// for not finding one, for a name they can't have, or for an empty drive.
fn refused(line: &str) -> bool {
    ["BAD NAME", "FILE NOT FOUND", "NOT FOUND"].contains(&line) || line.starts_with("DISC FAULT")
}

#[test]
fn the_rom_answers_its_command_and_help_and_nothing_else() {
    for kind in ALL {
        let mut running = Running::bare(kind);
        let rom = crate::sideways_rom::image(&build("ch14_rom.asm").bytes).unwrap();
        match &mut running.machine {
            Machine::Bbc(m) => m.add_sideways_rom(rom).map(|_| ()).unwrap(),
            Machine::Electron(m) => m.sys.add_sideways_rom(rom).map(|_| ()).unwrap(),
        }
        running.frames(if real() { 200 } else { 10 });
        let name = if kind == Kind::Electron { "AN ELECTRON" } else { "A BBC MICRO OR A MASTER" };
        for (typed, answer) in [("*HELP", "MACHINE 1.00"), ("*MACHINE", name), ("*machine", name), ("*MACHINERY", "BAD COMMAND"), ("*MACH", "BAD COMMAND"), ("*OTHER", "BAD COMMAND")] {
            running.acorn().type_text(&format!("\r\r\r{typed}\r"));
            running.frames(5);
            while running.acorn().typing() {
                running.frames(1);
            }
            // (The Master's *HELP stops at a full screen until SHIFT is held.)
            running.acorn().modifiers(real(), false);
            running.frames(if real() { 60 } else { 10 });
            running.acorn().modifiers(false, false);
            let text: Vec<String> = running.text().iter().map(|l| l.to_uppercase()).collect();
            let at = text.iter().rposition(|l| l.starts_with(">*")).unwrap();
            assert!(text[at + 1..].iter().any(|l| l == answer || real() && answer == "BAD COMMAND" && refused(l)), "{kind:?}, {typed}, at &{:04X}: {text:?}", running.pc());
            assert_eq!(text[at + 1..].iter().any(|l| l == name), answer == name);
        }
    }
}

/// The least of a host and a second processor's ROM that a program can print through: letters go over register 1, as
/// Acorn's note on the Tube has them, and the host keeps them at &2000. The program is in the ROM, which puts it in
/// its place and calls it.
const TUBE_HOST: &str = "
        org $C000
reset   sei
        cld
        ldx #0
wait    bit $FEE0
        bpl wait
        lda $FEE1
        sta $2000,x
        inx
        jmp wait
        org $FFFA
        word reset, reset, reset
";
const TUBE_CLIENT: &str = "
        .setcpu \"65C02\"
        org $F800
start   sei
        cld
        ldx #$FF
        txs
        ldx #0
copy    lda $FA00,x
        sta $0800,x
        lda $FB00,x
        sta $0900,x
        lda $F800,x
        sta $F800,x
        lda $FF00,x
        sta $FF00,x
        inx
        bne copy
        lda $FEF8
        jsr $0800
        lda #$2E
        jsr $FFEE
stop    jmp stop
        org $FFE7
        lda #$0A
        jsr $FFEE
        lda #$0D
        org $FFEE
print   bit $FEF8
        bvc print
        sta $FEF9
        rts
        org $FFFC
        word start
";

#[test]
fn the_second_processor_counts_the_primes() {
    let host = crate::bbc_machine::tests::assemble(TUBE_HOST, 0xC000);
    let mut client = crate::bbc_machine::tests::assemble(TUBE_CLIENT, 0xF800);
    let built = build("ch15_tube.asm");
    assert!(built.bytes.len() <= 0x200);
    client[0x200..0x200 + built.bytes.len()].copy_from_slice(&built.bytes);
    let mut bbc = Bbc::new(Model::B, &Roms::bbc(host, vec![0xFF; 16384], None), None);
    bbc.add_tube(&client).unwrap();
    bbc.break_key();
    for _ in 0..400 {
        bbc.frame().unwrap();
    }
    let mut numbers = vec![true; 49152];
    let mut primes = 0;
    for n in 2..numbers.len() {
        if numbers[n] {
            primes += 1;
            (n * 2..49152).step_by(n).for_each(|m| numbers[m] = false);
        }
    }
    let said: Vec<u8> = bbc.sys.ram[0x2000..0x2010].iter().copied().take_while(|b| *b != 0).collect();
    assert_eq!(String::from_utf8_lossy(&said), format!("{primes}\n\r."));
    assert_eq!(primes, 5051, "as chapter 15 says");
}

#[test]
fn the_master_never_shows_the_screen_being_drawn() {
    let mut running = Running::start(Kind::Master, "ch16_shadow.asm");
    running.frames(20);
    let mut tops = Vec::new();
    let mut shown = [0; 2];
    for _ in 0..200 {
        running.frames(1);
        shown[usize::from(running.bbc().sys.acccon & 1)] += 1;
        let picture = running.picture();
        // Seven whole rows of white, all the way across, and nothing else.
        let lines: Vec<usize> = (0..256).filter(|y| picture.colour(0, *y) == 7).collect();
        assert_eq!(lines.len(), 56, "{lines:?}");
        assert_eq!(lines[55] - lines[0], 55);
        assert_eq!(lines[0] % 8, 0);
        assert_eq!(picture.lit(), 56 * 640);
        tops.push(lines[0] / 8);
    }
    tops.dedup();
    assert!(tops.windows(2).all(|w| w[1] == (w[0] + 1) % 25), "a row at a time, to 24 and round: {tops:?}");
    assert!(tops.len() > 60 && shown.iter().all(|n| *n > 60), "from each memory in turn: {shown:?}");
    running.escape();
}

#[test]
fn the_electron_has_its_sky_to_line_100_and_the_bbc_micro_says_sorry() {
    let mut running = Running::start(Kind::Electron, "ch17_ula.asm");
    running.frames(20);
    for _ in 0..60 {
        running.frames(1);
        let picture = running.picture();
        let colours: Vec<u8> = (0..256).map(|y| picture.colour(0, y)).collect();
        let change = colours.iter().position(|c| *c == 4).unwrap();
        assert!((98..=102).contains(&change), "at {change}");
        assert!(colours[..change].iter().all(|c| *c == 6) && colours[change..].iter().all(|c| *c == 4));
    }
    // The note goes down as the counter goes up.
    let note = f64::from(running.at("note", 0));
    let heard = running.hear(1);
    let pitch = |n: f64| 1_000_000.0 / (32.0 * (n + 1.0));
    assert!(strength(&heard, pitch(note)) > strength(&heard, pitch(note) * 1.37) * 3.0);
    running.escape();
    let mut bbc = Running::start(Kind::Bbc, "ch17_ula.asm");
    bbc.frames(10);
    assert!(bbc.text().iter().any(|l| l == "This one is for the Electron."));
}

#[test]
fn unrolling_is_about_twice_as_fast() {
    for kind in ALL {
        let mut running = Running::start(kind, "ch18_speed.asm");
        // (It's in the operating system for a while as it changes mode, which looks like having left.)
        running.frames(if real() { 400 } else { 0 });
        running.until(600, "both are timed", Running::left);
        running.frames(10);
        let (slow, fast) = (running.at("slow_time", 0), running.at("fast_time", 0));
        assert!((1.8..2.4).contains(&(f64::from(slow) / f64::from(fast))), "{kind:?}: {slow}, {fast}");
        // 12 times 10K at 11 cycles is 68 hundredths of a second on a BBC Micro, less what interrupts take.
        assert!(if kind == Kind::Electron { slow > 120 } else { (68..90).contains(&slow) }, "{kind:?}: {slow}");
        let text = running.text();
        assert_eq!(&text[..2], &[format!("{slow:03}"), format!("{fast:03}")]);
    }
}

/// The game, played: the basket is steered under (or away from) what's falling.
struct Player {
    running: Running,
    stick: bool,
}

impl Player {
    fn new(kind: Kind, stick: bool) -> Player {
        let mut running = Running::start(kind, "ch19_game.asm");
        running.frames(10);
        let text: Vec<String> = running.text().iter().map(|line| line.to_uppercase()).collect();
        assert_eq!((text[6].trim(), text[20].trim(), text[26].trim()), ("STARDROP", "SPACE TO START", "BEST 00100"), "{kind:?}: {text:?}");
        let mut player = Player { running, stick };
        player.begin();
        player
    }

    fn begin(&mut self) {
        if self.stick {
            self.running.acorn().joystick("fire", true);
        } else {
            self.running.key(eframe::egui::Key::Space, true);
        }
        self.running.until(20, "the game starts", |r| r.at("lives", 0) == 3 && r.at("line", 3) >= 16);
        self.running.acorn().joystick("fire", false);
        self.running.key(eframe::egui::Key::Space, false);
        self.running.frames(5);
    }

    fn score(&self) -> usize {
        let (low, high) = (self.running.at("score", 0), self.running.at("score", 1));
        [high >> 4, high & 15, low >> 4, low & 15].iter().fold(0, |n, d| n * 10 + usize::from(*d)) * 10
    }

    fn steer(&mut self, way: i32) {
        use eframe::egui::Key as K;
        if self.stick {
            self.running.acorn().joystick("left", way < 0);
            self.running.acorn().joystick("right", way > 0);
        } else {
            self.running.key(K::Z, way < 0);
            self.running.key(K::X, way > 0);
        }
    }

    /// A frame, going for the lowest of one kind (0 stars, 1 rocks) and keeping out of the way of the other.
    fn play(&mut self, wanted: u8) {
        let r = &self.running;
        let basket = i32::from(r.at("basket", 0));
        let mut things: Vec<(u8, u8, i32)> = (0..4).map(|n| (r.at("line", n), r.at("kind", n), i32::from(r.at("column", n)))).collect();
        things.sort();
        let way = match things.last().copied() {
            Some((_, kind, column)) if kind == wanted => (column - 1 - basket).signum(),
            // Not this one: to whichever side there's room.
            Some((_, _, column)) if column + 1 >= basket - 2 && column <= basket + 5 => {
                if column >= 18 { -1 } else { 1 }
            }
            _ => 0,
        };
        self.steer(way);
        self.running.frames(1);
    }

    /// Whether the screen's memory, between the score and the ground, has just what it should: each shape once.
    fn no_ghosts(&mut self) {
        self.running.run_to_the_wait(false);
        let r = &self.running;
        let mut want = vec![0u8; 0x2800];
        let mut put = |shape: u16, column: u8, line: u8| {
            for y in 0..8u16 {
                for half in 0..2u16 {
                    let at = usize::from(u16::from(line) + y);
                    want[at / 8 * 320 + (usize::from(column) + usize::from(half)) * 8 + at % 8] ^= r.at("shapes", shape * 16 + y * 2 + half);
                }
            }
        };
        for n in 0..4 {
            put(u16::from(r.at("kind", n)), r.at("column", n), r.at("line", n));
        }
        put(2, r.at("basket", 0), 232);
        put(3, r.at("basket", 0) + 2, 232);
        // Rows 2 to 29: the score's above and the ground's below.
        assert!((640..9600).all(|at| r.peek(0x5800 + at as u16) == want[at]), "{:?}: something's left on the screen", r.kind);
    }
}

#[test]
fn the_game_scores_for_stars_and_gets_faster() {
    for (kind, stick) in [(Kind::Bbc, false), (Kind::Electron, false), (Kind::Master, false), (Kind::Bbc, true)] {
        let mut player = Player::new(kind, stick);
        let mut last = 0;
        for frame in 0..4000 {
            player.play(0);
            let score = player.score();
            assert!(score == last || score == last + 10, "{last} to {score}");
            if score != last {
                let caught = score / 10;
                let speed = u16::from_le_bytes([player.running.at("speed", 0), player.running.at("speed", 1)]);
                assert_eq!(usize::from(speed), 256 + caught * 16, "a sixteenth of a line faster for each");
            }
            last = score;
            if frame % 100 == 0 {
                player.no_ghosts();
            }
            if score >= 200 {
                break;
            }
        }
        assert!(last >= 200, "{kind:?}: {last}");
        player.steer(0);
        player.running.frames(3);
        let text = player.running.text();
        assert!(text[0].starts_with(&format!("{last:05}")) && text[0].contains("LIVES"), "{text:?}");
        player.running.escape();
    }
}

#[test]
fn the_game_ends_after_three_rocks_and_keeps_the_best_score() {
    for kind in ALL {
        let mut player = Player::new(kind, false);
        for _ in 0..4000 {
            if player.score() >= 150 {
                break;
            }
            player.play(0);
        }
        let mut lives = player.running.at("lives", 0);
        for _ in 0..6000 {
            player.play(1);
            let now = player.running.at("lives", 0);
            assert!(now == lives || now + 1 == lives);
            lives = now;
            if lives == 0 {
                break;
            }
        }
        assert_eq!(lives, 0, "{kind:?}");
        let score = player.score();
        player.steer(0);
        player.running.frames(20);
        assert!(player.running.text()[14].contains("GAME  OVER"), "{:?}", player.running.text());
        player.running.frames(120);
        let text = player.running.text();
        assert_eq!(text[26].trim(), format!("BEST {score:05}"), "{kind:?}: {text:?}");
        // And it starts again from nothing.
        player.begin();
        assert_eq!(player.score(), 0);
    }
}

#[test]
fn the_basket_stops_at_the_edges() {
    for (kind, stick) in [(Kind::Bbc, false), (Kind::Electron, false), (Kind::Master, true)] {
        let mut player = Player::new(kind, stick);
        for (way, edge) in [(-1, 0), (1, 36), (-1, 0)] {
            player.steer(way);
            player.running.frames(60);
            assert_eq!(player.running.at("basket", 0), edge, "{kind:?}");
        }
    }
}

/// Every frame's work is done within the frame, on the slowest of them too: the objects move once a frame.
#[test]
fn the_game_keeps_up_with_the_picture() {
    for kind in ALL {
        let mut player = Player::new(kind, false);
        let before = player.running.at("line", 0);
        assert!(before < 60);
        player.running.frames(50);
        let moved = player.running.at("line", 0) - before;
        assert!((49..=51).contains(&moved), "{kind:?}: {moved} lines in 50 frames at a line a frame");
    }
}

/// Writes the test's operating systems as ROMs, to take pictures of the program running the examples without
/// Acorn's: LIMONITER_HTCBBC_OUT is the folder.
#[test]
#[ignore]
fn write_the_test_roms() {
    let out = PathBuf::from(std::env::var("LIMONITER_HTCBBC_OUT").unwrap());
    for (kind, name) in [(Kind::Bbc, "bbc-mos.rom"), (Kind::Master, "master-mos.rom"), (Kind::Electron, "electron-mos.rom")] {
        std::fs::write(out.join(name), mos(kind).0).unwrap();
    }
}

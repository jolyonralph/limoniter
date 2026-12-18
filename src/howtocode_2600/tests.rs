//! Every example of How To Code: the Atari 2600, assembled and run on the built-in 2600.

use super::*;
use crate::atari2600::Scheme;
use crate::atari2600_machine::Atari2600;
use std::collections::BTreeMap;

/// The first line of the picture in an NTSC frame: the vertical blank's 37 come first.
const TOP: usize = 37;
const WIDTH: usize = 160;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/howtocode-2600/examples")
}

fn build_with(name: &str, values: &[(&str, &str)]) -> (Vec<u8>, BTreeMap<String, i64>) {
    let path = folder().join(name);
    let values: Vec<(String, String)> = values.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
    let text = crate::cli_assemble::set_values(&std::fs::read_to_string(&path).unwrap(), &values);
    let rom = crate::cli_assemble::assemble_for(&path, &text, Path::new("out.a26")).unwrap_or_else(|problems| panic!("{name}: {problems:#?}"));
    let symbols = crate::assemblers::assemble_own(crate::assemblers::Cpu::M6502, &path, &text).assembly.symbols;
    (rom, symbols.into_iter().collect())
}

/// Tries an example, for writing the guide: HTC2600 is the example's name, then words: TV=1 sets a value, a number
/// runs that many frames, left0, right0, up0, down0, fire0, reset, select, bw, a0 and their like press, -NAME lets
/// go, ?NAME shows a label's byte, and shot:FILE writes the last frame's colour values, whole.
#[test]
#[ignore]
fn try_an_example() {
    let asked = std::env::var("HTC2600").unwrap();
    for asked in asked.split(';') {
        let mut words = asked.split_whitespace();
        let name = words.next().unwrap();
        let words: Vec<&str> = words.collect();
        let values: Vec<(&str, &str)> = words.iter().filter_map(|w| w.split_once('=')).collect();
        let (rom, symbols) = build_with(name, &values);
        eprintln!("{name}: {} bytes, {:?}", rom.len(), crate::atari2600::detect(&rom));
        let mut atari = Atari2600::from_rom(&rom);
        for word in words.iter().filter(|w| !w.contains('=')) {
            if let Ok(frames) = word.parse::<usize>() {
                let mut lines = Vec::new();
                for _ in 0..frames {
                    atari.frame().unwrap();
                    lines.push(atari.last_frame().lines);
                }
                let runs: Vec<(usize, usize)> = lines.chunk_by(|a, b| a == b).map(|c| (c[0], c.len())).collect();
                eprintln!("  lines (and frames of them): {:?}", &runs[..runs.len().min(12)]);
            } else if let Some(file) = word.strip_prefix("shot:") {
                std::fs::write(file, &atari.last_frame().pixels).unwrap();
            } else if let Some(file) = word.strip_prefix("rom:") {
                std::fs::write(file, &rom).unwrap();
            } else if let Some(file) = word.strip_prefix("heard:") {
                let bytes: Vec<u8> = atari.heard.iter().map(|v| (v * 30.0).round() as u8).collect();
                std::fs::write(file, bytes).unwrap();
            } else if let Some(label) = word.strip_prefix('?') {
                eprintln!("  {label} = {:02X}", atari.peek(symbols[label] as u16));
            } else {
                press(&mut atari, word.trim_start_matches('-'), !word.starts_with('-'));
            }
        }
    }
}

fn press(atari: &mut Atari2600, what: &str, down: bool) {
    let n = usize::from(what.ends_with('1'));
    match what.trim_end_matches(['0', '1']) {
        "up" => atari.controls().sticks[n][0] = down,
        "down" => atari.controls().sticks[n][1] = down,
        "left" => atari.controls().sticks[n][2] = down,
        "right" => atari.controls().sticks[n][3] = down,
        "fire" => atari.set_fire(n, down),
        "reset" => atari.controls().reset = down,
        "select" => atari.controls().select = down,
        "bw" => atari.controls().colour = !down,
        "a" => atari.controls().difficulty_a[n] = down,
        other => panic!("{other}?"),
    }
}

/// Every example: each .asm that isn't included by the others.
fn examples() -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".asm") && !["vcs.asm", "startup.asm", "ch13_stubs.asm"].contains(&n.as_str())).collect();
    found.sort();
    found
}

/// An example running, with its labels to look at its variables by.
struct Running {
    atari: Atari2600,
    rom: Vec<u8>,
    symbols: BTreeMap<String, i64>,
}

impl Running {
    fn start(name: &str) -> Running {
        Running::start_with(name, &[])
    }

    fn start_with(name: &str, values: &[(&str, &str)]) -> Running {
        let (rom, symbols) = build_with(name, values);
        let mut running = Running { atari: Atari2600::from_rom(&rom), rom, symbols };
        // The first frame is only the lines before the first vertical sync.
        running.frames(2);
        running
    }

    fn frames(&mut self, frames: usize) {
        for _ in 0..frames {
            self.atari.frame().unwrap();
        }
    }

    /// A variable's byte, `n` on from its label.
    fn at(&self, label: &str, n: usize) -> u8 {
        self.atari.peek((self.symbols[label] + n as i64) as u16)
    }

    fn value(&self, label: &str) -> u8 {
        self.symbols[label] as u8
    }

    /// A byte of the cartridge's only 4K.
    fn rom_at(&self, label: &str, n: usize) -> u8 {
        self.rom[(self.symbols[label] & 0xFFF) as usize + n]
    }

    /// A line of the last picture: 0 is its first.
    fn line(&self, line: usize) -> &[u8] {
        &self.atari.last_frame().pixels[(TOP + line) * WIDTH..(TOP + line + 1) * WIDTH]
    }

    fn pixel(&self, x: usize, line: usize) -> u8 {
        self.line(line)[x]
    }

    /// The pixels of a line that are a colour.
    fn which(&self, line: usize, colour: u8) -> Vec<usize> {
        self.line(line).iter().enumerate().filter(|(_, v)| **v == colour).map(|(x, _)| x).collect()
    }
}

/// The pixels a byte lights from `x` on, going round the edge of the screen.
fn lit(byte: u8, x: usize) -> Vec<usize> {
    let mut out: Vec<usize> = (0..8).filter(|b| byte & 0x80 >> b != 0).map(|b| (x + b) % WIDTH).collect();
    out.sort();
    out
}

/// A line's 40 playfield blocks, from its six bytes as they're written: PF0, PF1 and PF2 for each half.
fn blocks(bytes: [u8; 6]) -> Vec<bool> {
    let half = |b: &[u8]| (4..8).map(|n| b[0] >> n & 1).chain((0..8).rev().map(|n| b[1] >> n & 1)).chain((0..8).map(|n| b[2] >> n & 1)).map(|b| b != 0).collect::<Vec<_>>();
    [half(&bytes[..3]), half(&bytes[3..])].concat()
}

fn blocks_of(line: &[u8], colour: u8) -> Vec<bool> {
    line.chunks(4).map(|c| {
        assert!(c.iter().all(|v| v == &c[0]), "a block is one colour");
        c[0] == colour
    }).collect()
}

#[test]
fn the_guide_is_in_the_program_and_unpacks() {
    assert!(files().iter().any(|(name, _)| *name == "README.md"));
    let folder = std::env::temp_dir().join(format!("limoniter-htc2600-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    crate::howtocode::unpack_files_to(files(), &folder).unwrap();
    assert!(folder.join("04-the-frame-and-the-startup.md").is_file());
    assert!(folder.join("examples/startup_demo.asm").is_file());
    let project = folder.join("mine");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("startup_demo.asm"), "my own").unwrap();
    assert!(copy_examples(&project).unwrap() > 15);
    assert_eq!(std::fs::read_to_string(project.join("startup_demo.asm")).unwrap(), "my own");
    assert!(project.join("startup.asm").is_file() && project.join("vcs.asm").is_file());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_guide_links_to_files_that_are_there() {
    crate::howtocode::check_links(files());
}

/// The game in one file includes nothing, and makes the same cartridge as it does with its includes.
#[test]
fn the_single_file_game_needs_nothing_beside_it() {
    let single = single_file_game();
    assert!(!single.lines().any(|line| line.trim_start().starts_with("include")), "no include left");
    assert!(single.contains("SWCHA           equ") && single.contains("NextFrame:") && single.contains("CheckHit:"));
    let alone = std::env::temp_dir().join(format!("limoniter-2600single-{}", std::process::id())).join("game.asm");
    let one = crate::cli_assemble::assemble_for(&alone, &single, Path::new("game.a26")).unwrap();
    assert_eq!(one, build_with("ch15_game.asm", &[]).0);
    // F9 knows it for a 2600's from its first lines.
    assert_eq!(crate::asm::output::Micro6502::said_in(single.lines()), Some(crate::asm::output::Micro6502::Atari2600));
}

/// Every example, for each TV: a cartridge of the size and kind it says, whose every frame has the TV's number of
/// lines, however the joysticks are pushed.
#[test]
fn every_example_makes_a_steady_picture_on_every_tv() {
    assert!(examples().len() >= 19, "{:?}", examples());
    for name in examples() {
        for (tv, lines) in [("0", 262), ("1", 312), ("2", 312)] {
            let mut running = Running::start_with(&name, &[("TV", tv)]);
            let kind = match name.as_str() {
                "ch13_f8.asm" => Scheme::F8,
                "ch13_superchip.asm" => Scheme::F6Sc,
                _ => Scheme::K4,
            };
            assert_eq!(crate::atari2600::detect(&running.rom), Some(kind), "{name}");
            for n in 0..700 {
                // Every way the joysticks go, each for a while; not the timer's button, which is there to be too long.
                for (k, what) in ["right0", "left1", "down0", "up1", "fire0", "left0", "right1", "up0", "down1", "fire1", "select", "a0", "a1"].iter().enumerate() {
                    if name != "ch12_timer.asm" || *what != "fire0" {
                        press(&mut running.atari, what, (n / 16) % (k + 3) == 1);
                    }
                }
                running.frames(1);
                assert_eq!(running.atari.last_frame().lines, lines, "{name} with TV {tv}, frame {n}");
            }
        }
    }
}

/// SetX's loop, and the tables timed code reads, are each inside a page, as their cycle counts need.
#[test]
fn what_is_timed_crosses_no_page() {
    for name in examples() {
        let (_, symbols) = build_with(&name, &[]);
        let same = |from: &str, to: &str, more: i64| {
            if let (Some(from), Some(to)) = (symbols.get(from), symbols.get(to)) {
                assert_eq!(from >> 8, (to + more) >> 8, "{name}: {from:04X} to {to:04X}");
            }
        };
        same("Divide", "Divide", 4);
        same("Left0", "Right2", 20);
        same("Stripes", "Stripes", 70);
        same("Font", "Font", if name.contains("superchip") { 0 } else { 79 });
    }
}

#[test]
fn the_startup_demo_gives_each_line_the_next_colour() {
    let mut running = Running::start("startup_demo.asm");
    for _ in 0..3 {
        let first = running.at("Frames", 0).wrapping_add(1);
        running.frames(1);
        for line in 0..192 {
            let colour = first.wrapping_add(line as u8) & 0xFE;
            assert!(running.line(line).iter().all(|v| *v == colour), "line {line}");
        }
    }
}

#[test]
fn colours_written_at_counted_cycles_show_at_the_pixels_the_example_says() {
    let running = Running::start("ch05_cycles.asm");
    let stripes = ["RED", "ORANGE", "YELLOW", "GREEN", "SKY", "BLUE", "PINK"];
    for line in 1..=95 {
        let row = running.line(line);
        assert!(row[..16].iter().chain(&row[121..]).all(|v| *v == 0));
        for (n, name) in stripes.iter().enumerate() {
            assert!(row[16 + n * 15..31 + n * 15].iter().all(|v| *v == running.value(name)), "line {line}, {name}");
        }
    }
    for line in 96..192 {
        let y = (127 - (line - 96)) / 16;
        let edge = 15 * y - 5;
        let row = running.line(line);
        assert!(row[..edge].iter().all(|v| *v == running.value("GREEN")) && row[edge..].iter().all(|v| *v == running.value("BLUE")), "line {line}: {edge}");
    }
}

#[test]
fn the_two_line_kernel_draws_each_player_from_its_own_line() {
    let mut running = Running::start("ch05_two_line.asm");
    let mut odd = [false; 2];
    for _ in 0..200 {
        let tops = [running.at("Y0", 0), running.at("Y1", 0)].map(usize::from);
        running.frames(1);
        for (n, (colour, x, shape)) in [("RED", 56, "Shape0"), ("YELLOW", 96, "Shape1")].into_iter().enumerate() {
            odd[n] |= tops[n] % 2 == 1;
            for line in 0..192 {
                // The picture's line 1 is the first of the first pair.
                let row = (line as i64 - 1 - tops[n] as i64).div_euclid(2);
                let byte = if (0..8).contains(&row) { running.rom_at(shape, row as usize) } else { 0 };
                assert_eq!(running.which(line, running.value(colour)), lit(byte, x), "{colour} at {}, line {line}", tops[n]);
            }
        }
    }
    assert!(odd == [true, true], "on odd lines too");
}

#[test]
fn the_playfields_are_drawn_as_their_tables_say() {
    let running = Running::start("ch06_playfield.asm");
    for line in 1..192 {
        let row = (line - 1) / 8;
        let half = ["Left0", "Left1", "Left2"].map(|l| running.rom_at(l, row));
        let mut expected = blocks([half[0], half[1], half[2], 0, 0, 0]);
        expected.truncate(20);
        let mirrored: Vec<bool> = expected.iter().rev().copied().collect();
        expected.extend(mirrored);
        assert_eq!(blocks_of(running.line(line), running.value("GREY")), expected, "line {line}");
        if let Some(sky) = expected.iter().position(|on| !on) {
            assert_eq!(running.pixel(sky * 4, line), running.rom_at("Sky", row));
        }
    }
    let running = Running::start("ch06_asymmetric.asm");
    for row in 0..21 {
        let bytes = ["Left0", "Left1", "Left2", "Right0", "Right1", "Right2"].map(|l| running.rom_at(l, row));
        for line in 0..9 {
            assert_eq!(blocks_of(running.line(2 + row * 9 + line), running.value("YELLOW")), blocks(bytes), "row {row}, line {line}");
        }
    }
}

/// SetX puts each of the five objects at every pixel it's asked for.
#[test]
fn setx_puts_every_object_at_every_pixel() {
    let mut running = Running::start("ch07_position.asm");
    let objects = [("RED", 8), ("YELLOW", 8), ("RED", 2), ("YELLOW", 4), ("WHITE", 8)];
    for place in 0..160u8 {
        for n in 0..5 {
            let address = (running.symbols["Places"] + n) as u16;
            running.atari.poke(address, &[(place + 31 * n as u8) % 160]);
        }
        let places: Vec<usize> = (0..5).map(|n| usize::from(running.at("Places", n))).collect();
        running.frames(1);
        for (n, (colour, width)) in objects.into_iter().enumerate() {
            let mut expected: Vec<usize> = (0..width).map(|w| (places[n] + w) % WIDTH).collect();
            expected.sort();
            assert_eq!(running.which(20 + 38 * n, running.value(colour)), expected, "object {n} at {}", places[n]);
        }
    }
}

#[test]
fn nusiz_makes_the_copies_and_widths_the_chapter_says() {
    let running = Running::start("ch07_sizes.asm");
    let yellow = running.value("YELLOW");
    // The F's top row is 8 pixels, its first copy at 20; the missile's at 8.
    let copies: [&[usize]; 8] = [&[0], &[0, 16], &[0, 32], &[0, 16, 32], &[0, 64], &[0], &[0, 32, 64], &[0]];
    for (band, copies) in copies.iter().enumerate() {
        let stretch = match band {
            5 => 2,
            7 => 4,
            _ => 1,
        };
        let missile = 1 << (band & 3);
        let late = usize::from(stretch > 1);
        let mut expected: Vec<usize> = copies.iter().flat_map(|c| (0..8 * stretch).map(move |x| 20 + late + c + x).chain((0..missile).map(move |x| 8 + c + x))).collect();
        expected.sort();
        expected.dedup();
        assert_eq!(running.which(band * 24 + 2, yellow), expected, "band {band}");
        // Reflected, the F's lowest rows are at its right-hand side.
        let reflected = running.which(band * 24 + 19, yellow);
        assert!(reflected.contains(&(20 + late + 8 * stretch - 1)), "band {band}: {reflected:?}");
    }
}

#[test]
fn the_ball_bounces_and_never_stays_in_a_wall() {
    let mut running = Running::start("ch07_bounce.asm");
    let mut seen = [[255u8, 0]; 2];
    let mut touching = 0;
    for _ in 0..4000 {
        running.frames(1);
        for (n, range) in seen.iter_mut().enumerate() {
            let at = running.at("Place", n);
            *range = [range[0].min(at), range[1].max(at)];
        }
        let (x, y) = (i32::from(running.at("Place", 0)), i32::from(running.at("Place", 1)));
        touching += i32::from((72..84).contains(&x) && (76..112).contains(&y));
    }
    assert!(running.at("Hits", 0) > 10, "{} bounces", running.at("Hits", 0));
    assert!(seen[0][0] < 8 && seen[0][1] > 148 && seen[1][0] < 12 && seen[1][1] > 176, "it goes wall to wall: {seen:?}");
    assert!(seen[0][0] > 0 && seen[0][1] < 159 && seen[1][0] > 4 && seen[1][1] < 186, "and no further: {seen:?}");
    assert!(touching < 200, "nor stays in the box: {touching}");
}

/// The digits of a score drawn from pixel `x`, the first line of it `line`, read back by the program's own font.
fn score_shown(running: &Running, x: usize, line: usize, colour: u8) -> String {
    (0..6).map(|digit| {
        let rows: Vec<u8> = (0..8).map(|row| (0..8).fold(0, |byte, b| byte << 1 | u8::from(running.pixel(x + digit * 8 + b, line + row) == colour))).collect();
        let found = (0..10).find(|d| (0..8).all(|row| running.rom_at("Font", d * 8 + 7 - row) == rows[row]));
        found.map_or('?', |d| char::from(b'0' + d as u8))
    }).collect()
}

fn score_kept(running: &Running) -> String {
    (0..3).map(|n| format!("{:02X}", running.at("Score", n))).collect()
}

#[test]
fn the_score_shows_six_different_digits() {
    for x in ["52", "53", "54", "55"] {
        let mut running = Running::start_with("ch08_score.asm", &[("SCORE_X", x)]);
        let score = running.symbols["Score"] as u16;
        for digits in [[0x12, 0x34, 0x56], [0x78, 0x90, 0x99], [0x99, 0x99, 0x98]] {
            running.atari.poke(score, &digits);
            for _ in 0..3 {
                let kept = score_kept(&running);
                running.frames(1);
                assert_eq!(score_shown(&running, x.parse().unwrap(), 91, running.value("YELLOW")), kept, "from pixel {x}");
            }
        }
        assert_eq!(score_kept(&running), "000001", "round from 999999 to 0");
    }
}

#[test]
fn the_colour_chart_shows_all_128_colours() {
    let running = Running::start("ch09_colours.asm");
    for hue in 0..16 {
        for shade in 0..8 {
            let x = 16 + shade * 15;
            assert_eq!(running.pixel(x, 5 + hue * 12), (hue * 16 + shade * 2) as u8);
            assert_eq!(running.pixel(x + 14, 5 + hue * 12), (hue * 16 + shade * 2) as u8);
        }
    }
}

/// The tune's first note, B, is heard alone, at its pitch: the TIA's two ticks a line, halved and divided by 32.
/// Both voices come to their ends together.
#[test]
fn the_tune_is_in_tune_and_in_time() {
    let mut running = Running::start("ch10_tune.asm");
    running.atari.heard.clear();
    running.frames(10);
    let heard: Vec<bool> = running.atari.heard.iter().map(|v| *v > 0.0).collect();
    let rises: Vec<usize> = (1..heard.len()).filter(|&i| heard[i] && !heard[i - 1]).collect();
    assert!(rises.len() > 50 && rises.windows(2).all(|w| w[1] - w[0] == 64), "{rises:?}");
    // 31,400 ticks a second over 64 is 491 Hz: B is 494.
    let tunes = (running.symbols["Tunes"] & 0xFFF) as usize;
    let bass = (running.symbols["Bass"] & 0xFFF) as usize;
    let length = |from: usize| running.rom[from..].iter().take_while(|b| **b != 0).map(|b| u32::from(b >> 5)).sum::<u32>();
    assert_eq!((length(tunes), length(bass)), (64, 64), "eight bars each");
    let notes: Vec<u8> = running.rom[tunes..].iter().take_while(|b| **b != 0).map(|b| b & 31).collect();
    // Played right through: every note of the tune, in order, and round again.
    let mut running = Running::start("ch10_tune.asm");
    let mut played = Vec::new();
    let mut next = running.at("Next", 0);
    played.push(running.at("Pitch", 0));
    for _ in 0..64 * 14 + 20 {
        running.frames(1);
        if running.at("Next", 0) != next {
            next = running.at("Next", 0);
            played.push(running.at("Pitch", 0));
        }
    }
    assert_eq!(&played[..notes.len()], &notes[..]);
    assert_eq!(played[notes.len()], notes[0], "round again");
}

#[test]
fn the_tones_follow_the_joystick() {
    let mut running = Running::start("ch10_tones.asm");
    assert_eq!((running.at("Kind", 0), running.at("Pitch", 0)), (4, 15));
    press(&mut running.atari, "up0", true);
    running.frames(16);
    press(&mut running.atari, "up0", false);
    press(&mut running.atari, "left0", true);
    running.frames(24);
    press(&mut running.atari, "left0", false);
    assert_eq!((running.at("Kind", 0), running.at("Pitch", 0)), (6, 12));
    running.frames(1);
    assert_eq!(running.which(45, running.value("YELLOW"))[0], 16 + 6 * 8);
    assert_eq!(running.which(96 + 45, running.value("GREEN"))[0], 16 + 12 * 4);
    press(&mut running.atari, "fire0", true);
    running.frames(2);
    running.atari.heard.clear();
    running.frames(2);
    assert!(running.atari.heard.iter().all(|v| *v == 0.0), "the button stops it");
}

#[test]
fn the_input_example_shows_the_joysticks_and_switches() {
    let mut running = Running::start("ch11_input.asm");
    let place = |r: &Running| [r.at("Across", 0), r.at("Across", 1), r.at("Down", 0), r.at("Down", 1)];
    assert_eq!(place(&running), [40, 112, 88, 88]);
    for what in ["right0", "up0", "left1", "down1"] {
        press(&mut running.atari, what, true);
    }
    running.frames(10);
    assert_eq!(place(&running), [50, 102, 78, 98]);
    for what in ["right0", "up0", "left1", "down1"] {
        press(&mut running.atari, what, false);
    }
    running.frames(1);
    // Each player, rows 8 and 9 of its shape the whole 8 pixels across.
    let (red, green) = (running.value("RED"), running.value("GREEN"));
    assert_eq!(running.which(1 + 78 + 8, red), (50..58).collect::<Vec<_>>());
    assert_eq!(running.which(1 + 98 + 8, green), (102..110).collect::<Vec<_>>());
    for what in ["fire0", "a1"] {
        press(&mut running.atari, what, true);
    }
    running.frames(2);
    assert_eq!(running.which(1 + 78 + 8, running.value("WHITE")), (50..58).collect::<Vec<_>>(), "white while its button's down");
    assert_eq!(running.which(1 + 98 + 8, green).len(), 16, "twice as wide");
    press(&mut running.atari, "bw", true);
    running.frames(2);
    assert_eq!(running.which(1 + 98 + 8, green & 0x0F).len(), 16, "grey");
    press(&mut running.atari, "select", true);
    running.frames(5);
    assert_eq!(running.at("Shape", 0), 16, "SELECT counts once, however long it's held");
    press(&mut running.atari, "select", false);
    running.frames(2);
    assert_eq!(running.at("Shape", 0), 16);
    press(&mut running.atari, "reset", true);
    running.frames(2);
    assert_eq!(place(&running), [40, 112, 88, 88]);
    assert_eq!(running.at("Shape", 0), 0);
}

/// The built-in 2600 has no paddles, so the one it reads never charges; MAME's are tried by hand (see WRITING.md).
#[test]
fn with_no_paddles_the_paddle_example_reads_the_last_line() {
    let mut running = Running::start("ch11_paddles.asm");
    running.frames(3);
    assert_eq!(running.at("Reading", 0), 190);
    assert_eq!(running.which(180, running.value("YELLOW")), (152..160).collect::<Vec<_>>());
}

#[test]
fn the_timer_example_shows_the_time_left_and_what_too_much_work_does() {
    let mut running = Running::start("ch12_timer.asm");
    let mut seen = Vec::new();
    for _ in 0..128 {
        let spare = usize::from(running.at("Spare", 0));
        running.frames(1);
        assert_eq!((0..192).filter(|l| running.pixel(80, *l) == running.value("GREEN")).count(), spare * 4);
        seen.push(spare);
    }
    assert!(*seen.iter().min().unwrap() < 10 && *seen.iter().max().unwrap() > 30, "{seen:?}");
    press(&mut running.atari, "fire0", true);
    let mut lines = Vec::new();
    for _ in 0..10 {
        running.frames(1);
        lines.push(running.atari.last_frame().lines);
    }
    assert!(lines[2..].iter().any(|l| *l > 262), "{lines:?}");
}

#[test]
fn both_banks_of_the_f8_cartridge_draw_on_every_frame() {
    let mut running = Running::start("ch13_f8.asm");
    for _ in 0..5 {
        running.frames(1);
        // Each digit's middle rows, 12 lines a row, four pixels to a bit: 0's side and 1's stem.
        let red = running.which(1 + 12 * 3 + 5, running.value("RED"));
        let yellow = running.which(1 + 96 + 12 * 3 + 5, running.value("YELLOW"));
        assert_eq!((red.len(), yellow.len()), (20, 8), "{red:?} {yellow:?}");
        assert_eq!(red[0], yellow[0] - 8);
    }
    // Started in either bank, it comes up the same.
    for bank in 0..2usize {
        let vector = u16::from_le_bytes([running.rom[bank * 4096 + 0xFFC], running.rom[bank * 4096 + 0xFFD]]);
        assert_eq!(vector, 0xFFE0);
        assert_eq!(running.rom[bank * 4096 + 0xFE0..bank * 4096 + 0xFF6], running.rom[0xFE0..0xFF6]);
    }
}

/// The message scrolls in from the right, a block every four frames: its letters as bank 1 has them, in the order
/// bank 0 says, through the Superchip's RAM.
#[test]
fn the_superchip_message_scrolls_across() {
    let mut running = Running::start("ch13_superchip.asm");
    let yellow = running.value("YELLOW");
    let mut columns: Vec<[bool; 8]> = Vec::new();
    let mut frames = running.at("Frames", 0);
    while columns.len() < 66 + 40 {
        running.frames(1);
        // The picture drawn after a scroll: Frames goes up before it's drawn, and the scroll comes after.
        let now = running.at("Frames", 0);
        if frames & 3 == 0 {
            columns.push(std::array::from_fn(|row| running.pixel(158, 48 + row * 12 + 5) == yellow));
        }
        frames = now;
    }
    let letter = |c: u8| -> Vec<[bool; 8]> { (0..6).map(|column| std::array::from_fn(|row| running.rom[0x1100 + usize::from(c - 32) * 8 + row] & 0x80 >> column != 0)).collect() };
    let expected: Vec<[bool; 8]> = b"HOW TO CODE".iter().flat_map(|c| letter(*c)).collect();
    assert!(columns.windows(expected.len()).any(|w| w == &expected[..]), "{columns:?}");
    // And the whole line across is what the RAM holds.
    let bytes: [u8; 6] = std::array::from_fn(|n| running.atari.peek(0xF080 + n as u16 * 8 + 2));
    running.frames(1);
    assert_eq!(blocks_of(running.line(48 + 2 * 12 + 5), yellow), blocks(bytes));
}

#[test]
fn the_zones_show_twelve_sprites_from_two_players() {
    let mut running = Running::start("ch14_zones.asm");
    for n in 0..320 {
        let places: Vec<[usize; 2]> = (0..6).map(|z| [running.at("Left", z), running.at("Right", z)].map(usize::from)).collect();
        running.frames(1);
        for (zone, at) in places.iter().enumerate() {
            let shape = |table: &str, row: usize| running.rom_at("Shapes", usize::from(running.rom_at(table, zone)) + 7 - row);
            for row in 0..8 {
                let line = running.line(zone * 32 + 6 + row * 2);
                let colours = [running.rom_at("Colours0", zone), running.rom_at("Colours1", zone)];
                let left = lit(shape("Pictures0", row), at[0]);
                let right: Vec<usize> = lit(shape("Pictures1", row), at[1]).into_iter().filter(|x| !left.contains(x)).collect();
                for (colour, expected) in [(colours[0], left), (colours[1], right)] {
                    let seen: Vec<usize> = (0..WIDTH).filter(|x| line[*x] == colour).collect();
                    assert_eq!(seen, expected, "frame {n}, zone {zone}, row {row}, at {at:?}");
                }
            }
        }
    }
}

/// How many ducks are drawn in a row of the game: its beaks' row is 2 pixels wide and 2 more, so by the body's.
fn ducks_drawn(running: &Running, row: usize) -> Vec<usize> {
    let colour = running.rom_at("Colours", row);
    // The duck's sixth row, 7 pixels wide, after 12 lines of score and 4 of setting up.
    running.which(12 + row * 40 + 4 + 2 * 10 + 2, colour)
}

/// A game played through: ducks are shot where the shot touched them, the score shown is the points they're worth,
/// and the time runs out.
#[test]
fn duck_row_plays_from_start_to_finish() {
    let mut running = Running::start("ch15_game.asm");
    assert_eq!(running.at("Playing", 0), 0);
    running.frames(30);
    press(&mut running.atari, "reset", true);
    running.frames(2);
    press(&mut running.atari, "reset", false);
    assert_eq!((running.at("Playing", 0), running.at("Time", 0)), (1, 16));
    press(&mut running.atari, "fire0", true);
    let mut expected = 0u32;
    let mut shot = 0;
    let mut heard = false;
    let mut frames = 0;
    let ducks = |r: &Running| [r.at("Ducks", 0), r.at("Ducks", 1), r.at("Ducks", 2)];
    while running.at("Playing", 0) == 1 && frames < 3000 {
        frames += 1;
        // The gun goes from side to side.
        press(&mut running.atari, "right0", frames / 70 % 2 == 0);
        press(&mut running.atari, "left0", frames / 70 % 2 == 1);
        let before = ducks(&running);
        let score = score_kept(&running);
        let at = i32::from(running.at("ShotX", 0));
        let shot_y = running.at("ShotY", 0);
        running.frames(1);
        heard |= running.atari.heard.iter().any(|v| *v > 0.0);
        assert_eq!(score_shown(&running, 54, 3, running.value("WHITE")), score, "frame {frames}");
        for row in 0..3 {
            let now = running.at("Ducks", row);
            // Drawn: as many as there were before this frame's shot was looked at.
            // The shot, in front of them, can hide two of a duck's pixels.
            let (drawn, whole) = (ducks_drawn(&running, row).len(), 7 * before[row].count_ones() as usize);
            assert!(drawn == whole || (shot_y < 0x80 && (whole - 2..whole).contains(&drawn)), "frame {frames}, row {row}, {:03b}: {drawn}", before[row]);
            if now != before[row] {
                shot += 1;
                let gone = if now == 7 { before[row] } else { before[row] ^ now };
                assert_eq!(gone.count_ones(), 1, "one at a time");
                let duck = (i32::from(running.at("RowX", row)) + 32 * (2 - gone.trailing_zeros() as i32)) % 160;
                assert!((-1..=7).contains(&((at - duck + 80).rem_euclid(160) - 80)), "shot at {at}, duck at {duck}");
                expected += [30, 20, 10][row] * if now == 7 { 2 } else { 1 };
            }
        }
        assert_eq!(score_kept(&running), format!("{expected:06}"));
    }
    assert!(shot > 12, "{shot} ducks shot");
    assert!(heard);
    // 16 steps of 120 frames, 32 seconds.
    assert!((16 * 120 - 3..=16 * 120).contains(&frames), "{frames} frames");
    press(&mut running.atari, "fire0", false);
    running.frames(60);
    assert_eq!(score_kept(&running), format!("{expected:06}"), "the score stays when it's over");
    press(&mut running.atari, "fire0", true);
    running.frames(2);
    assert_eq!((running.at("Playing", 0), score_kept(&running).as_str()), (1, "000000"), "the button starts another");
}

/// Every example drawn in MAME, where it's installed, is the picture drawn here, pixel for pixel.
#[test]
fn mame_draws_the_examples_as_they_are_drawn_here() {
    for name in examples() {
        // MAME has a joystick where the paddles would be, as the built-in 2600 has, but reads an empty socket its own way.
        if name == "ch11_paddles.asm" {
            continue;
        }
        let (rom, _) = build_with(&name, &[]);
        let Some(shot) = crate::atari2600_machine::tests::mame_shows(&format!("htc-{}", name.trim_end_matches(".asm")), &rom) else { return };
        let mut atari = Atari2600::from_rom(&rom);
        let mut best = usize::MAX;
        // MAME's picture is after two seconds, about 120 frames.
        for n in 0..140 {
            let before = atari.last_frame().clone();
            atari.frame().unwrap();
            if n >= 100 {
                match crate::atari2600_machine::tests::agrees_with_mame(&shot, &before, atari.last_frame()) {
                    Ok(_) => {
                        best = 0;
                        break;
                    }
                    Err(wrong) => best = best.min(wrong),
                }
            }
        }
        eprintln!("{name}: {best} pixels differ from MAME's");
        assert_eq!(best, 0, "{name}: {best} pixels differ at best");
    }
}

/// Writes every example's cartridge to target/howtocode-2600, for each TV, to run in an emulator.
#[test]
#[ignore]
fn write_the_examples() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/howtocode-2600");
    std::fs::create_dir_all(&out).unwrap();
    for name in examples() {
        for (tv, word) in [("0", "ntsc"), ("1", "pal"), ("2", "secam")] {
            std::fs::write(out.join(format!("{}-{word}.a26", name.trim_end_matches(".asm"))), build_with(&name, &[("TV", tv)]).0).unwrap();
        }
    }
}

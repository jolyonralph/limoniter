//! That the manual is true: its links lead somewhere, its examples assemble, those for the hardware draw what the
//! pictures in it show, and its index of registers is the emulator's own.

use super::*;
use limoniter_amiga::aaa::{machine::{Machine, Setup}, monica, reg};
use std::collections::HashSet;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/aaa-manual")
}

fn page(name: &str) -> String {
    String::from_utf8_lossy(files().iter().find(|(file, _)| *file == name).unwrap().1).replace("\r\n", "\n")
}

/// An example as an AmigaDOS program, as `limoniter --assemble` makes it.
fn build(name: &str) -> Vec<u8> {
    let path = folder().join("examples").join(name);
    crate::cli_assemble::assemble(&path, &std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|problems| panic!("{name}: {problems:?}"))
}

#[test]
fn its_links_lead_to_files_that_are_there() {
    crate::howtocode::check_links(files());
    // And every example is in the contents.
    let readme = page("README.md");
    for (name, _) in files() {
        if let Some(example) = name.strip_prefix("examples/").and_then(|name| name.strip_suffix(".s")) {
            assert!(readme.contains(example), "{example} is in the contents");
        }
    }
}

#[test]
fn every_example_assembles() {
    let sources: Vec<&str> = files().iter().filter_map(|(name, _)| name.strip_prefix("examples/")).filter(|name| name.ends_with(".s")).collect();
    assert_eq!(sources.len(), 17);
    for name in sources {
        assert!(build(name).starts_with(&[0, 0, 3, 0xF3]), "{name} is an AmigaDOS program");
    }
}

/// Puts a program's hunks where they'd go, code and data in fast RAM and what's for the chips in video RAM, and starts it
/// by its second way in, the one for a machine with no system.
fn start(name: &str, a5000: bool) -> Machine {
    start_program(name, &build(name), a5000)
}

pub(crate) fn start_program(name: &str, program: &[u8], a5000: bool) -> Machine {
    let longs: Vec<u32> = program.as_chunks::<4>().0.iter().map(|long| u32::from_be_bytes(*long)).collect();
    let mut at = 0;
    let mut next = || {
        at += 1;
        longs[at - 1]
    };
    assert_eq!((next(), next()), (0x3F3, 0));
    let count = next() as usize;
    // The first and the last of them.
    let (_, _) = (next(), next());
    let sizes: Vec<u32> = (0..count).map(|_| next()).collect();
    // Where start_program puts the first, and room for the stack that it makes after that.
    let (mut fast, mut video) = (0x07D0_0000, 0x1_0000);
    let places: Vec<u32> = sizes.iter().enumerate().map(|(n, size)| {
        let to = if size >> 30 == 1 { &mut video } else { &mut fast };
        let place = *to;
        *to += ((size & 0x3FFF_FFFF) * 4).next_multiple_of(8);
        if n == 0 {
            assert!(*to < 0x07D7_0000);
            *to = 0x07D8_1000;
        }
        place
    }).collect();
    let mut hunks: Vec<Vec<u8>> = Vec::new();
    while hunks.len() < count {
        let mut bytes = match next() & 0x3FFF_FFFF {
            0x3E9 | 0x3EA => (0..next()).flat_map(|_| next().to_be_bytes()).collect(),
            0x3EB => vec![0; next() as usize * 4],
            other => panic!("{name}: a hunk of kind {other:X}"),
        };
        loop {
            match next() & 0x3FFF_FFFF {
                0x3F2 => break,
                0x3EC => loop {
                    let how_many = next();
                    if how_many == 0 {
                        break;
                    }
                    let to = places[next() as usize];
                    for _ in 0..how_many {
                        let offset = next() as usize;
                        let long: &mut [u8; 4] = (&mut bytes[offset..offset + 4]).try_into().unwrap();
                        *long = (u32::from_be_bytes(*long) + to).to_be_bytes();
                    }
                },
                0x3F0 => loop {
                    let words = next();
                    if words == 0 {
                        break;
                    }
                    (0..=words).for_each(|_| _ = next());
                },
                other => panic!("{name}: a hunk of kind {other:X}"),
            }
        }
        hunks.push(bytes);
    }
    let mut machine = Machine::new(&Setup {
        ntsc: false,
        rom: vec![0; 0x8_0000],
        extension: Vec::new(),
        fast: if a5000 { 8 } else { 4 },
        accelerator: a5000.then(|| limoniter_amiga::accelerator::Accelerator::m68040(33)),
        dsp: a5000,
    }).unwrap();
    for (bytes, place) in hunks.iter().zip(&places).skip(1) {
        machine.hardware.poke(*place, bytes);
    }
    machine.start_program(&hunks[0], 4);
    machine
}

/// What's on the monitor, row after row, and how many colours are in it.
fn picture(machine: &Machine) -> (Vec<u32>, usize) {
    let board = &machine.hardware.board;
    let shown: Vec<u32> = board.picture.iter().map(|colour| colour & 0xFF_FFFF).collect();
    let colours = shown.iter().collect::<HashSet<_>>().len();
    (shown, colours)
}

fn after(name: &str, frames: usize, a5000: bool) -> (Vec<u32>, usize) {
    let mut machine = start(name, a5000);
    (0..frames).for_each(|_| machine.frame());
    picture(&machine)
}

fn many(shown: &[u32], colour: u32) -> usize {
    shown.iter().filter(|pixel| **pixel == colour).count()
}

#[test]
fn the_displays_examples_draw_what_their_pictures_show() {
    // All of 32 reds by 32 greens, which take it more than a second to work out.
    assert_eq!(after("ch06_start.s", 240, false).1, 1024);
    // The last of the four kinds has colours of 24 bits.
    assert!(after("ch07_kinds.s", 240, false).1 > 3_000);
    // Sixteen new colours on each of 300 lines.
    assert!(after("ch08_colours.s", 240, false).1 > 4_000);
}

#[test]
fn the_blitters_examples_draw_what_their_pictures_show() {
    let (shown, colours) = after("ch09_blits.s", 60, false);
    assert!(colours > 100 && [0x60_0000, 0x00_6000, 0x00_0060].iter().all(|block| many(&shown, *block) == 25_500), "{colours}");
    // The balls move, and all that's ever on the screen is balls: each is wiped before it's drawn again.
    let mut machine = start("ch09_chain.s", false);
    (0..60).for_each(|_| machine.frame());
    let first = picture(&machine).0;
    (0..200).for_each(|_| machine.frame());
    let second = picture(&machine).0;
    let lit = |shown: &[u32]| shown.iter().filter(|pixel| **pixel != 0).count();
    assert!(first != second && lit(&first).abs_diff(lit(&second)) < lit(&first) / 4, "{} {}", lit(&first), lit(&second));
}

/// The blue bars are the red ones in order: each column's top is no lower than the one's before it.
#[test]
fn the_blitter_sorts() {
    let (shown, _) = after("ch09_sort.s", 60, false);
    let mut heights = Vec::new();
    let rows = shown.as_chunks::<{ monica::WIDTH }>().0;
    // The blue that there's most of below the reds.
    let blue = rows.iter().flat_map(|row| row.iter()).copied().find(|c| c & 0xFF > 0xC0 && c >> 16 < 0x80).expect("blue bars");
    for x in 0..monica::WIDTH {
        let height = rows.iter().filter(|row| row[x] == blue).count();
        if height > 0 {
            heights.push(height);
        }
    }
    assert!(heights.len() > 300 && heights.is_sorted() && heights[0] * 4 < heights[heights.len() - 1], "{heights:?}");
}

#[test]
fn the_sprites_and_the_genlocks_examples_draw_what_their_pictures_show() {
    assert!(after("ch10_sprites.s", 30, false).1 > 10);
    let mut machine = start("ch12_genlock.s", false);
    (0..60).for_each(|_| machine.frame());
    // The disc is whole in every frame.
    let mut sizes = Vec::new();
    for _ in 0..20 {
        machine.frame();
        sizes.push(many(&picture(&machine).0, 0xA0_40A0));
    }
    assert!(sizes[0] > 1_500 && sizes.iter().all(|size| size.abs_diff(sizes[0]) * 20 < sizes[0]), "{sizes:?}");
}

/// The four notes that chapter 11 names are in what's heard, and louder than what's between them.
#[test]
fn the_sounds_example_plays_its_chord() {
    let mut machine = start("ch11_sound.s", false);
    (0..30).for_each(|_| machine.frame());
    machine.hardware.sound = Some(Vec::new());
    (0..60).for_each(|_| machine.frame());
    // One of these for each colour clock: 16 to a sample is still plenty.
    let sound: Vec<f64> = machine.hardware.sound.take().unwrap().as_chunks::<16>().0.iter().map(|chunk| chunk.iter().map(|[left, right]| f64::from(*left) + f64::from(*right)).sum()).collect();
    let rate = 3_546_895.0 / 16.0;
    let loud = |note: f64| {
        let (sine, cosine) = sound.iter().enumerate().fold((0.0, 0.0), |(sine, cosine), (n, sample)| {
            let turn = std::f64::consts::TAU * note * n as f64 / rate;
            (sine + sample * turn.sin(), cosine + sample * turn.cos())
        });
        sine.hypot(cosine)
    };
    for [note, between] in [[220.0, 250.0], [329.63, 380.0], [440.0, 500.0], [554.37, 600.0]] {
        assert!(loud(note) > 10.0 * loud(between), "{note}: {} and {}", loud(note), loud(between));
    }
}

/// The DSP's picture, and that nothing's said of its programs.
#[test]
fn the_dsp_draws_its_rings() {
    assert_eq!(after("ch14_dsp.s", 90, true).1, 33);
    for name in ["ch14_load.dsp", "ch14_rings.dsp"] {
        let made = limoniter_dsp3210::asm::assemble_files(Path::new(name), &page(&format!("examples/{name}")), 0, &|_| Err(String::new()));
        assert_eq!((made.problems, made.warnings), (vec![], vec![]), "{name}");
    }
}

/// The scene after converting: the balls are drawn in the first part of the frame, as the chapter says.
#[test]
fn the_converted_game_runs() {
    let (shown, colours) = after("ch16_after.s", 200, false);
    assert!(colours > 80, "{colours}");
    assert!(many(&shown, 0xFF_FFFF) > 1_000);
}

/// Chapter 17's offsets are the ones the emulator goes by, by name.
#[test]
fn the_index_of_registers_is_the_emulators() {
    let known = [
        ("VHPOSRX", reg::VHPOSRX), ("DMACONRX", reg::DMACONRX), ("INTREQRX", reg::INTREQRX), ("DMACONX", reg::DMACONX), ("INTENAX", reg::INTENAX),
        ("COINTREW", reg::COINTREW), ("COPBLITLC", reg::COPBLITLC), ("COPRET", reg::COPRET), ("GENERALW", reg::GENERALW), ("BLTFUNCX", reg::BLTFUNCX),
        ("BLTLFUNCX", reg::BLTLFUNCX), ("BLTADATX", reg::BLTADATX), ("BPLOFFN", reg::BPLOFFN), ("HTOTALX", reg::HTOTALX), ("DIWSTRTX", reg::DIWSTRTX),
    ];
    let index = page("17-registers.md");
    for (name, offset) in known {
        let row = index.lines().find(|row| row.starts_with("| `$") && row.contains(&format!("`{name}`"))).unwrap_or_else(|| panic!("{name} is in the index"));
        let cells: Vec<&str> = row.split('|').collect();
        let place = cells[2].split_whitespace().position(|word| word == format!("`{name}`")).unwrap();
        assert_eq!(cells[1].split_whitespace().nth(place), Some(format!("`${offset:X}`").as_str()), "{name}");
    }
}

/// A program of the manual's kind, with `data` in video RAM: what `limoniter --assemble` makes of it, run for a few frames.
fn shown(init: &str, data: &str) -> Machine {
    let source = format!("\tinclude\t\"aaa.i\"\n\tinclude\t\"start.i\"\nInit:\tlea\tList,a0\n{init}\tCEND\n\tmove.l\t#List,COP1LCX(a5)\n\trts\nFrame:\trts\n{data}\n\tSECTION\troom,BSS_C\nNothing: ds.l\t64\nList:\tds.l\t256\nEmpty:\tds.b\t640*100\n");
    let program = crate::cli_assemble::assemble(&folder().join("examples/shown.s"), &source).unwrap_or_else(|problems| panic!("{problems:?}\n{init}"));
    let mut machine = start_program("shown", &program, false);
    (0..4).for_each(|_| machine.frame());
    machine
}

/// Everything Paint exports for AAA, as the chips show it: its pixels are the picture's.
#[test]
fn the_chips_show_what_paint_exports() {
    use crate::paint::{format::{preset, Kind}, ham_encode, page::{Page, Surface}, raw::{self, Layout, Output}};
    const HEIGHT: usize = 64;
    let colour = |x: usize, y: usize| [(x * 255 / 639) as u8, (y * 4) as u8, ((x / 8 * 37 + y / 8 * 91) % 256) as u8];
    let cases = [
        ("amiga-aaa-ham10", Layout::Consecutive), ("amiga-aaa-ham10", Layout::Interleaved), ("amiga-aaa-ham8", Layout::Consecutive),
        ("amiga-aaa-true", Layout::Guns), ("amiga-aaa-32k", Layout::Words), ("amiga-aaa-true", Layout::PackHy),
        ("amiga-aaa-256", Layout::Chunky), ("amiga-aaa-16", Layout::Chunky), ("amiga-aaa-packlut", Layout::PackLut), ("amiga-aaa-256", Layout::Consecutive),
    ];
    std::thread::scope(|scope| {
        for (id, layout) in cases {
            scope.spawn(move || {
                let mut format = preset(id).unwrap();
                format.height = HEIGHT;
                let mut page = Page::new(format);
                let count = page.palette.colours.len();
                // Blocks of two colours for the packed kinds, and as many as there can be for the rest.
                let packed = matches!(layout, Layout::PackLut | Layout::PackHy);
                let place = |i: usize| {
                    let (x, y) = (i % 640, i / 640);
                    if packed { (x / 4 * 4 + usize::from((x * 7 + y * 3 + x * y) % 5 > 2) * 2, y / 4 * 4) } else { (x, y) }
                };
                page.layers[0].surface = if page.format.kind == Kind::Indexed { Surface::Indexed((0..640 * HEIGHT).map(|i| { let (x, y) = place(i); ((x * 3 + y * 11) % count) as u8 }).collect()) } else { Surface::Rgb((0..640 * HEIGHT).map(|i| { let (x, y) = place(i); colour(x, y) }).collect()) };
                if page.is_ham() {
                    page.ham_encode_fresh(&ham_encode::Options::quick());
                }
                let options = raw::Options { layout, output: Output::Source, label: "pic".into(), ..raw::likely(&page) };
                let options = if layout.direct() { options } else { raw::Options { palette: raw::PaletteForm::Long, ..options } };
                let made = raw::export(&page, &options).unwrap();
                assert!(made.blocks.is_none_or(|(changed, _)| changed == 0));

                let (planes, kind) = match layout {
                    Layout::Words => (1, "CHUNKY"),
                    Layout::Guns => (5, "HYBRID"),
                    Layout::PackLut => (1, "PACKLUT"),
                    Layout::PackHy => (1, "PACKHY"),
                    Layout::Chunky if made.planes == 4 => (1, "HALF4"),
                    Layout::Chunky => (1, "HALF8"),
                    _ => (made.planes, "0"),
                };
                let con0 = 0x8001 | (planes & 7) << 12 | (planes >> 3) << 4 | if page.is_ham() { 0x80 } else { 0 };
                let mut init = String::new();
                if !made.palette.is_empty() {
                    init += &format!("\tlea\tpic_palette,a1\n\tlea\tCOLORNW(a5),a2\n\tmove.w\t#{},d0\n.colour:\tmove.l\t(a1)+,(a2)+\n\tdbra\td0,.colour\n", made.palette.len() / 4 - 1);
                }
                init += &format!("\tmove.w\t#${con0:X},d0\n\tmove.w\t#{kind}|CLOCK28|BRDBLNK,d1\n\tbsr\tTop\n\tCLONG\tDIWSTOPX,#({}<<16)|898\n", 40 + HEIGHT);
                if matches!(layout, Layout::Consecutive | Layout::Interleaved) {
                    // The picture's edge less 34 for more than eight planes, and less 18 for up to eight.
                    let first: usize = 258 - if planes > 8 { 34 } else { 18 };
                    let place = |x: usize| x >> 2 | (x >> 1 & 1) << 15;
                    init += &format!("\tCWORD\tDDFSTRT,#{}\n\tCWORD\tDDFSTOP,#{}\n", place(first), place(first + 608));
                    let apart = if layout == Layout::Interleaved { made.row_bytes } else { made.plane_bytes };
                    if layout == Layout::Interleaved {
                        init += &format!("\tCWORD\tBPL1MOD,#{0}\n\tCWORD\tBPL2MOD,#{0}\n", made.row_bytes * (planes - 1));
                    }
                    for plane in 0..planes {
                        let register = if plane < 6 { format!("BPL1PTX+{}", plane * 4) } else { format!("BPL7PTX+{}", (plane - 6) * 4) };
                        init += &format!("\tCLONG\t{register},#pic+{}\n", plane * apart);
                    }
                } else if layout == Layout::Guns {
                    init += "\tCLONG\tBPL1PTX,#pic_blue\n\tCLONG\tBPL1PTX+8,#pic_green\n\tCLONG\tBPL1PTX+16,#pic_red\n";
                } else {
                    init += "\tCLONG\tBPL1PTX,#pic\n";
                }
                let machine = shown(&init, &format!("\tSECTION\tpicture,DATA_C\n{}", made.source.unwrap()));
                let flat = page.flatten();
                for (i, want) in flat.rgb.iter().enumerate() {
                    let (x, y) = (i % 640, i / 640);
                    // The chips leave the lower three of a 16-bit pixel's guns at 0, where Paint fills them.
                    let want = if layout == Layout::Words { want.map(|v| v & 0xF8) } else { *want };
                    let seen = machine.hardware.board.pixel(40 + y, 258 + x) & 0xFF_FFFF;
                    assert_eq!(seen, u32::from_be_bytes([0, want[0], want[1], want[2]]), "{id} as {layout:?} at {x}, {y}");
                }
            });
        }
    });
}

/// And its sprites, of each width, joined and not, over a picture of colour 0.
#[test]
fn the_chips_show_the_sprites_paint_exports() {
    use crate::paint::{format::Format, page::{Page, Surface}, sprite_out};
    for (wide, colours, width, fine) in [(32, 4, 100, true), (64, 16, 100, true), (128, 4, 200, true), (128, 16, 128, false)] {
        let mut page = Page::new(Format::custom(width, 30, colours));
        for (n, colour) in page.palette.colours.iter_mut().enumerate() {
            *colour = [n as u8 * 15, 255 - n as u8 * 9, 7 + n as u8];
        }
        page.layers[0].surface = Surface::Indexed((0..width * 30).map(|i| ((i % width * 3 + i / width * 5) / 4 % colours) as u8).collect());
        let source = sprite_out::aaa_source(&page, wide, fine, "ship").unwrap();
        let mut init = "\tlea\tship_colours,a1\n\tlea\tCOLORNW+(17*4)(a5),a2\n\tmoveq\t#14,d0\n.colour:\tmove.l\t(a1)+,(a2)+\n\tdbra\td0,.colour\n\tmove.w\t#HIRES|PLANES1|ENBPLCN3,d0\n\tmove.w\t#HALF8|CLOCK28|BRDBLNK,d1\n\tbsr\tTop\n\tCLONG\tDIWSTOPX,#(140<<16)|898\n\tCWORD\tBPLCON2,#$24\n\tCLONG\tBPL1PTX,#Empty\n\tlea\tship_table,a1\n".to_string();
        let count = sprite_out::aaa_count(&page, wide);
        for n in 0..8 {
            init += &if n < count { format!("\tCLONG\tSPRPTX+{},(a1)+\n\tCLONG\tSPRPOSX+{},#ship_WIDTH\n", n * 4, n * 8) } else { format!("\tCLONG\tSPRPTX+{},#Nothing\n\tCLONG\tSPRPOSX+{},#0\n", n * 4, n * 8) };
        }
        init += "\tmove.l\t#SETCLRX|SPRENX,DMACONX(a5)\n";
        let machine = shown(&init, &source);
        let flat = page.flatten();
        for y in 0..34 {
            for x in 0..640 {
                let across = if fine { x } else { x / 2 };
                let pen = if y < 30 && across < width { flat.index[y * width + across] } else { 0 };
                let want = if pen == 0 { [0; 3] } else { page.palette.colours[usize::from(pen)] };
                let seen = machine.hardware.board.pixel(40 + y, 258 + x) & 0xFF_FFFF;
                assert_eq!(seen, u32::from_be_bytes([0, want[0], want[1], want[2]]), "{wide} wide, {colours} colours, at {x}, {y}");
            }
        }
    }
}

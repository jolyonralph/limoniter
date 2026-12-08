//! The layer on the built-in Spectrum: assembled with Limoniter's own assembler, started from a snapshot, run for
//! frames with keys held, and checked in RAM (the layer's variables, by label) and in screen memory against a
//! reference drawing made here in Rust.

use super::harness::{self, Run};
use super::*;
use crate::running::{Format, Machine, Runnable};
use rustzx_core::zx::keys::ZXKey;

const PLAYER: usize = 0;

/// A sprite as the reference draws it.
#[derive(Clone, Copy)]
struct Sprite {
    x: usize,
    y: usize,
    frame: usize,
    colour: u8,
}

/// The playfield as the Spectrum should show it: 160 lines of 32 bytes of bitmap, then 20 rows of 32 attributes, from
/// the room's map and the sprites (drawn in the order given).
fn reference(art: &Art, map: &[u8], sprites: &[Sprite], colour_mode: bool) -> Vec<u8> {
    let (gfx, attrs) = art.tile_tables();
    let mut bitmap = vec![0u8; 160 * 32];
    let mut attr = vec![0u8; 20 * 32];
    for row in 0..20 {
        for col in 0..32 {
            let tile = usize::from(map[row * 32 + col]);
            attr[row * 32 + col] = attrs[tile];
            for line in 0..8 {
                bitmap[(row * 8 + line) * 32 + col] = gfx[tile * 8 + line];
            }
        }
    }
    for s in sprites {
        let bytes = Art::frame_bytes(&art.frames[s.frame]);
        let shift = s.x % 8;
        for r in 0..16 {
            let picture = (u32::from(bytes[r * 4]) << 16 | u32::from(bytes[r * 4 + 1]) << 8) >> shift;
            let mask = ((u32::from(bytes[r * 4 + 2]) << 16 | u32::from(bytes[r * 4 + 3]) << 8 | 0xFF) >> shift) | (!(0xFF_FFFFu32 >> shift) & 0xFF_FFFF);
            for k in 0..3 {
                if (shift == 0 && k == 2) || s.x / 8 + k > 31 {
                    continue;
                }
                let at = (s.y + r) * 32 + s.x / 8 + k;
                let (p, m) = ((picture >> (16 - 8 * k)) as u8, (mask >> (16 - 8 * k)) as u8);
                bitmap[at] = (bitmap[at] & m) | p;
            }
        }
        if colour_mode && s.colour != 0xFF {
            let columns = if s.x % 8 == 0 { 2 } else { 3 };
            let rows = if s.y % 8 == 0 { 2 } else { 3 };
            for row in s.y / 8..s.y / 8 + rows {
                for col in s.x / 8..s.x / 8 + columns {
                    attr[row * 32 + col] = (attr[row * 32 + col] & 0x38) | s.colour;
                }
            }
        }
    }
    bitmap.extend(attr);
    bitmap
}

/// The same from what's on the Spectrum's screen.
fn shown(run: &Run) -> Vec<u8> {
    let screen = run.screen();
    let mut out = Vec::new();
    for y in 0..160 {
        let at = crate::zx_screen::row_offset(y);
        out.extend_from_slice(&screen[at..at + 32]);
    }
    out.extend_from_slice(&screen[6144..6144 + 640]);
    out
}

fn first_difference(want: &[u8], got: &[u8]) -> String {
    match want.iter().zip(got).position(|(a, b)| a != b) {
        Some(i) if i < 160 * 32 => format!("bitmap line {} byte {}: want ${:02X}, got ${:02X}", i / 32, i % 32, want[i], got[i]),
        Some(i) => format!("attribute row {} column {}: want ${:02X}, got ${:02X}", (i - 5120) / 32, (i - 5120) % 32, want[i], got[i]),
        None => String::new(),
    }
}

fn map_of(run: &Run) -> Vec<u8> {
    run.bytes("map", 640)
}

fn sprites_of(run: &Run, n: usize) -> Vec<Sprite> {
    (0..n)
        .map(|i| {
            let e = run.sprite(i);
            Sprite { x: usize::from(e[1]), y: usize::from(e[2]), frame: usize::from(e[3]), colour: e[4] }
        })
        .collect()
}

fn check_screen(run: &Run, art: &Art, n: usize, what: &str) {
    let want = reference(art, &map_of(run), &sprites_of(run, n), run.byte("colour_mode") != 0);
    let got = shown(run);
    assert!(want == got, "{what}: {}", first_difference(&want, &got));
}

#[test]
fn it_assembles_into_the_memory_it_says() {
    let art = demo_art();
    let text = demo_source(8);
    let a = harness::assemble(&text);
    assert!(a.ok(), "{:?}", harness::problems(&a));
    assert!(a.warnings.is_empty(), "{:?}", a.warnings.iter().map(|w| &w.message).collect::<Vec<_>>());
    assert_eq!(a.lowest(), Some(0x8000));
    let sym = |name: &str| a.symbols[name];
    assert_eq!(sym("tile_gfx"), 0x8000);
    assert_eq!(sym("tile_attr"), 0x8100);
    assert_eq!(sym("entry_point"), a.start().unwrap());
    // The tape holds the tables and the code; the workspace and the shifted sprites after it aren't on it.
    let tape_end = a.highest().unwrap();
    assert_eq!(tape_end, sym("code_end"), "nothing but the code and tables is emitted");
    assert!(sym("shifted_end") < 0xFB00, "shifted sprites end at ${:X}", sym("shifted_end"));
    assert_eq!(sym("map") % 256, 0);
    assert_eq!(sym("sprites") % 256, 0);
    assert_eq!(sym("shifted") % 256, 0);
    // The tables in the image are the art's.
    let (gfx, attrs) = art.tile_tables();
    assert_eq!(a.image(0x8000, 0x8100), gfx);
    assert_eq!(a.image(0x8100, 0x8120), attrs);
    assert_eq!(a.image(sym("room_map"), sym("room_map") + 640), art.map);
    println!("code and tables: $8000 to ${tape_end:04X} = {} bytes; workspace to ${:04X}; shifted sprites ${:04X} to ${:04X} ({} bytes)", tape_end - 0x8000, sym("vars_end"), sym("shifted"), sym("shifted_end"), sym("shifted_end") - sym("shifted"));
}

#[test]
fn the_interrupt_counts_frames_and_ticks_keep_up() {
    let mut run = Run::start(&demo_source(4));
    run.frames(60);
    let frames = run.word("frames");
    assert!((59..=61).contains(&frames), "{frames} interrupts in 60 frames");
    assert_eq!(run.byte("ticks_done"), frames as u8, "a tick for every interrupt");
    assert_eq!(run.word("slow_frames"), 0, "50 Hz with a player and 4 bugs");
    assert_eq!(run.spectrum.registers().im, 2, "IM 2");
}

#[test]
fn the_room_and_the_sprites_are_drawn() {
    let art = demo_art();
    let mut run = Run::start(&demo_source(0));
    run.frames(3);
    check_screen(&run, &art, 1, "the room with the player");
    // Spot checks from the tables: a brick in the corner, and its colour.
    let (gfx, attrs) = art.tile_tables();
    assert_eq!(run.screen()[crate::zx_screen::row_offset(0)], gfx[8]);
    assert_eq!(run.screen()[6144], attrs[1]);
    // The player: x 24, y 136, drawn where the entry says.
    let e = run.sprite(PLAYER);
    assert_eq!((e[0], e[1], e[2], e[5], e[6]), (3, 24, 136, 24, 136), "shown and drawn at its place");
}

#[test]
fn a_sprite_is_right_at_every_shift_and_row_and_leaves_nothing_behind() {
    let art = demo_art();
    let mut run = Run::start(&demo_source(0));
    run.set_byte("sprite_count", 4);
    for n in 1..4 {
        run.show(n, true);
    }
    run.frames(2);
    // Three bugs and the player, each moved a pixel across and down every frame: all eight shifts, rows crossing cell
    // rows and thirds of the screen, every step checked against the reference, so what was erased is checked too.
    for s in 0..24usize {
        let (a, b, c) = (s % 8, s / 8, s);
        run.place(1, (40 + c) as u8, (24 + c) as u8, 2, 1);
        run.place(2, (130 + a) as u8, (60 + c / 2) as u8, 3, 2);
        run.place(3, (200 + a) as u8, (110 + c / 2 + b) as u8, 1, 0xFF);
        run.frames(2);
        check_screen(&run, &art, 4, &format!("step {s}"));
    }
    // The corners of the playfield.
    for (x, y) in [(0u8, 0u8), (240, 0), (0, 144), (240, 144), (239, 143)] {
        run.place(1, x, y, 2, 3);
        run.frames(2);
        check_screen(&run, &art, 4, &format!("corner {x},{y}"));
    }
    // Without colours of their own they take the cell's ink.
    run.set_byte("colour_mode", 0);
    run.place(1, 41, 25, 2, 3);
    run.frames(3);
    check_screen(&run, &art, 4, "no colours");
    // A hidden sprite is erased and stays out.
    run.show(1, false);
    run.frames(2);
    let all = sprites_of(&run, 4);
    let want = reference(&art, &map_of(&run), &[all[0], all[2], all[3]], false);
    assert!(want == shown(&run), "hidden: {}", first_difference(&want, &shown(&run)));
}

#[test]
fn sprites_that_overlap_are_drawn_in_order_and_erased_cleanly() {
    let art = demo_art();
    let mut run = Run::start(&demo_source(0));
    run.set_byte("sprite_count", 4);
    for n in 1..4 {
        run.show(n, true);
    }
    run.place(3, 150, 100, 3, 3);
    run.frames(3);
    // Two bugs and a third crossing them, close enough to share cells all the way, moving a pixel a frame.
    for s in 0..40usize {
        run.place(1, (100 + s) as u8, (40 + s / 2) as u8, 2, 1);
        run.place(2, (112 + s / 3) as u8, (66 + s % 5) as u8, 3, 2);
        run.place(3, (120 + s) as u8, (72 + s % 3) as u8, 2, 0xFF);
        run.frames(4);
        let mut all = sprites_of(&run, 4);
        all[1..].sort_by_key(|s| s.y);
        let want = reference(&art, &map_of(&run), &all, true);
        assert!(want == shown(&run), "overlap step {s}: {}", first_difference(&want, &shown(&run)));
    }
}

#[test]
fn the_keys_move_the_player() {
    let art = demo_art();
    let mut run = Run::start(&demo_source(0));
    run.frames(5);
    let at = |run: &Run| (run.sprite(PLAYER)[1], run.sprite(PLAYER)[2]);
    let (x0, y0) = at(&run);
    // P right, O left, Q up, A down: 2 pixels a tick.
    run.hold(ZXKey::P);
    run.frames(10);
    run.release(ZXKey::P);
    let (x1, _) = at(&run);
    assert!(x1 > x0 && (x1 - x0) % 2 == 0 && (16..=22).contains(&(x1 - x0)), "right moved {}", x1 - x0);
    run.hold(ZXKey::O);
    run.frames(5);
    run.release(ZXKey::O);
    let (x2, _) = at(&run);
    assert!(x2 < x1 && (x1 - x2) % 2 == 0, "left");
    run.hold(ZXKey::Q);
    run.frames(10);
    run.release(ZXKey::Q);
    let (_, y1) = at(&run);
    assert!(y1 < y0 && (y0 - y1) % 2 == 0, "up");
    run.hold(ZXKey::A);
    run.frames(4);
    run.release(ZXKey::A);
    let (_, y2) = at(&run);
    assert!(y2 > y1, "down");
    run.frames(3);
    check_screen(&run, &art, 1, "after moving about");
    // Held into the edge, it stops there.
    run.hold(ZXKey::O);
    run.frames(80);
    assert_eq!(at(&run).0, 0);
    run.release(ZXKey::O);
    run.hold(ZXKey::Q);
    run.frames(80);
    assert_eq!(at(&run).1, 0);
    run.release(ZXKey::Q);
}

#[test]
fn cursor_keys_kempston_sinclair_and_redefined_keys_all_work() {
    let player_x = |run: &Run| run.sprite(PLAYER)[1];
    let mut run = Run::start(&demo_source(0));
    run.frames(5);
    // Cursor keys: Caps Shift with 8 is right; without the shift the 8 does nothing.
    let x = player_x(&run);
    run.hold(ZXKey::N8);
    run.frames(6);
    assert_eq!(player_x(&run), x, "8 alone isn't a cursor key");
    run.hold(ZXKey::Shift);
    run.frames(6);
    assert!(player_x(&run) > x, "Caps Shift and 8 move right");
    run.release(ZXKey::N8);
    run.release(ZXKey::Shift);
    run.frames(3);
    // Kempston.
    let x = player_x(&run);
    run.spectrum.kempston("left", true);
    run.frames(6);
    run.spectrum.kempston("left", false);
    assert!(player_x(&run) < x, "Kempston left");
    run.frames(3);
    // Sinclair joystick 1 (6 7 8 9 0) when it's the one chosen: 7 is right.
    run.set_byte("input_mode", 1 << 3);
    let x = player_x(&run);
    run.hold(ZXKey::P);
    run.frames(6);
    assert_eq!(player_x(&run), x, "the keys are off");
    run.release(ZXKey::P);
    run.hold(ZXKey::N7);
    run.frames(6);
    run.release(ZXKey::N7);
    assert!(player_x(&run) > x, "Sinclair 1 right");
    // Sinclair joystick 2 (1 2 3 4 5): 1 is left.
    run.set_byte("input_mode", 1 << 4);
    let x = player_x(&run);
    run.hold(ZXKey::N1);
    run.frames(6);
    run.release(ZXKey::N1);
    assert!(player_x(&run) < x, "Sinclair 2 left");
    // The key table is redefinable: right on Z.
    run.set_byte("input_mode", 1);
    run.set_bytes("key_table", 0, &[0xFE, 0x02]);
    let x = player_x(&run);
    run.hold(ZXKey::P);
    run.frames(4);
    assert_eq!(player_x(&run), x, "P is no longer right");
    run.release(ZXKey::P);
    run.hold(ZXKey::Z);
    run.frames(6);
    run.release(ZXKey::Z);
    assert!(player_x(&run) > x, "Z is right now");
}

#[test]
fn fire_scores_once_a_press_and_a_diamond_redraws_its_cell() {
    let art = demo_art();
    let mut run = Run::start(&demo_source(0));
    run.frames(3);
    run.hold(ZXKey::Space);
    run.frames(10);
    run.release(ZXKey::Space);
    run.frames(3);
    assert_eq!(run.word("score"), 10, "one press, ten points");
    assert!(run.spectrum.screen_text()[20].starts_with("SCORE 00010"), "{:?}", run.spectrum.screen_text()[20]);
    // A diamond at row 14, column 6: the player's middle over it takes it.
    assert_eq!(run.byte_at("map", 14 * 32 + 6), 4);
    run.place(PLAYER, 6 * 8 - 8, 14 * 8 - 8, 0, 6);
    run.frames(3);
    assert_eq!(run.byte_at("map", 14 * 32 + 6), 0, "the diamond is gone from the map");
    assert_eq!(run.word("score"), 60);
    // The cell was redrawn with the sprite over it: all of the screen is right.
    check_screen(&run, &art, 1, "after the pickup");
    run.place(PLAYER, 100, 100, 0, 6);
    run.frames(3);
    check_screen(&run, &art, 1, "after moving off");
    let (gfx, attrs) = art.tile_tables();
    assert_eq!(run.screen()[crate::zx_screen::row_offset(14 * 8)..][6], gfx[0]);
    assert_eq!(run.screen()[6144 + 14 * 32 + 6], attrs[0]);
}

#[test]
fn the_status_bar_shows_the_score_lives_name_and_air() {
    let mut run = Run::start(&demo_source(0));
    run.frames(3);
    let text = run.spectrum.screen_text();
    assert!(text[20].starts_with("SCORE 00000"), "{:?}", text[20]);
    assert!(text[20].contains("LIVES 3"), "{:?}", text[20]);
    assert_eq!(text[21], "PROVING GROUND");
    assert!(text[22].starts_with("AIR"), "{:?}", text[22]);
    // The air bar: 224 pixels is 28 whole cells, bright green; air 100 is 12 cells and 4 pixels.
    run.set_byte("air", 224);
    run.set_byte("status_dirty", 1);
    run.frames(2);
    let screen = run.screen();
    let line = |row: usize, col: usize, l: usize| screen[crate::zx_screen::row_offset(row * 8 + l) + col];
    assert!((4..32).all(|c| (0..8).all(|l| line(22, c, l) == 0xFF)));
    assert_eq!(screen[6144 + 22 * 32 + 4], 0x44);
    run.set_byte("air", 100);
    run.set_byte("status_dirty", 1);
    run.frames(2);
    let screen = run.screen();
    let line = |row: usize, col: usize, l: usize| screen[crate::zx_screen::row_offset(row * 8 + l) + col];
    assert!((4..16).all(|c| line(22, c, 0) == 0xFF));
    assert_eq!(line(22, 16, 3), 0xF0, "four pixels of the next cell");
    assert!((17..32).all(|c| line(22, c, 5) == 0));
    run.set_byte("lives", 2);
    run.set_word("score", 12345);
    run.set_byte("status_dirty", 1);
    run.frames(2);
    let text = run.spectrum.screen_text();
    assert!(text[20].starts_with("SCORE 12345") && text[20].contains("LIVES 2"), "{:?}", text[20]);
}

#[test]
fn the_bugs_patrol_between_their_ends() {
    let mut run = Run::start(&demo_source(3));
    run.frames(2);
    let mut seen = [(255u8, 0u8); 3];
    for _ in 0..400 {
        run.frames(1);
        for (i, s) in seen.iter_mut().enumerate() {
            let x = run.sprite(1 + i)[1];
            s.0 = s.0.min(x);
            s.1 = s.1.max(x);
        }
    }
    for (i, (low, high)) in seen.iter().enumerate() {
        assert!(*low >= 7 && *high <= 233, "bug {i} went from {low} to {high}");
        assert!(high - low > 150, "bug {i} patrols {low} to {high}");
    }
    // They have their own heights.
    let ys: Vec<u8> = (1..4).map(|i| run.sprite(i)[2]).collect();
    assert!(ys[0] < ys[1] && ys[1] < ys[2]);
    assert!(run.spectrum.screen_text()[20].starts_with("SCORE"));
    // And they're on the screen: where each was drawn, the screen differs from the bare room in most of the bug's pixels.
    run.frames(1);
    let bare = reference(&demo_art(), &map_of(&run), &[], true);
    let got = shown(&run);
    for i in 1..4 {
        let e = run.sprite(i);
        assert_eq!(e[0], 3, "bug {i} is shown and drawn");
        let (ox, oy) = (usize::from(e[5]), usize::from(e[6]));
        let changed: u32 = (0..16).flat_map(|r| (0..3).map(move |k| (r, k))).map(|(r, k)| (bare[(oy + r) * 32 + ox / 8 + k] ^ got[(oy + r) * 32 + ox / 8 + k]).count_ones()).sum();
        assert!(changed > 60, "bug {i} at {ox},{oy} is on the screen ({changed} pixels differ from the room)");
    }
}

/// What the beam showed in the last frame, against what the frame's work left in screen memory: the number of
/// playfield pixels that differ (a sprite caught half erased, or half drawn).
fn tearing(run: &mut Run) -> usize {
    use crate::zx_machine::WIDTH;
    let ram = run.screen();
    let picture = run.spectrum.picture().to_vec();
    let mut wrong = 0;
    for y in 0..160 {
        for x in 0..256 {
            let ink = ram[crate::zx_screen::row_offset(y) + x / 8] & (0x80 >> (x % 8)) != 0;
            let attr = ram[6144 + (y / 8) * 32 + x / 8];
            let colour = crate::zx_screen::colour(if ink { attr & 7 } else { (attr >> 3) & 7 }, attr & 0x40 != 0);
            let at = ((24 + y) * WIDTH + 32 + x) * 4;
            if picture[at..at + 3] != [colour.r(), colour.g(), colour.b()] {
                wrong += 1;
            }
        }
    }
    wrong
}

#[test]
fn the_beam_never_sees_a_sprite_erased_when_the_sprites_are_spread_out() {
    // The built-in Spectrum draws each line as the beam reaches it, so a sprite that's drawn late shows as it was. With the
    // player and 3 bugs (heights 8, 24, 40) every frame's picture is the memory's.
    let mut run = Run::start(&demo_source(3));
    run.hold(ZXKey::P);
    for _ in 0..120 {
        run.frames(1);
        assert_eq!(tearing(&mut run), 0);
    }
    // The player alone, standing, and moving up and down.
    let mut run = Run::start(&demo_source(0));
    run.hold(ZXKey::Q);
    for _ in 0..60 {
        run.frames(1);
        assert_eq!(tearing(&mut run), 0);
    }
    // Eight bugs and the player, packed from the top: the frame is slow, and what's drawn after the beam went by shows next
    // frame: reported, not asserted.
    let mut run = Run::start(&demo_source(8));
    let torn: usize = (0..50).map(|_| {
        run.frames(1);
        tearing(&mut run)
    }).sum();
    println!("8 bugs and the player: {torn} pixels differ from memory in 50 frames");
}

#[test]
fn effects_make_sound_and_silence_costs_nothing() {
    let mut run = Run::start_heard(&demo_source(0));
    run.frames(10);
    assert_eq!(run.spectrum.loudest(), 0.0, "nothing plays until asked");
    run.hold(ZXKey::Space);
    run.frames(3);
    run.release(ZXKey::Space);
    assert!(run.spectrum.loudest() > 0.0, "the blip is heard");
    run.frames(12);
    assert_eq!(run.byte("fx_left"), 0, "and ends");
    // Noise: effect 3 started by hand.
    let mut run = Run::start_heard(&demo_source(0));
    run.frames(3);
    let effect = run.addr("effect_3");
    run.set_word("fx_seg", effect + 4);
    run.set_bytes("fx_left", 0, &[8, 20, 3, 1]);
    run.frames(4);
    assert!(run.spectrum.loudest() > 0.0, "noise is heard");
}

#[test]
fn the_border_flashes_and_returns() {
    let mut run = Run::start(&demo_source(0));
    run.frames(3);
    assert_eq!(run.byte("port_fe") & 7, 0);
    run.place(PLAYER, 40, 104, 0, 6);
    run.frames(2);
    assert_eq!(run.byte("port_fe") & 7, 5, "cyan after a diamond");
    run.frames(6);
    assert_eq!(run.byte("port_fe") & 7, 0, "black again");
}

#[test]
fn the_release_tape_loads_with_its_screen_and_runs() {
    let text = demo_source(2);
    let assembly = harness::assemble(&text);
    assert!(assembly.ok());
    let screen = loading_screen("GAME KIT", "LIMONITER'S 48K LAYER");
    let tape = release_tap(&assembly, "gamekit", &screen).expect("a tape");
    // A BASIC loader, the screen, the code: three files of two blocks.
    let (blocks, _) = crate::basic::tape_blocks(&tape);
    assert_eq!(blocks.len(), 6);
    assert_eq!(blocks[0][0], 0);
    assert_eq!(blocks[3].len(), 6912 + 2);
    let run = Runnable { machine: Machine::Spectrum48, format: Format::Tap, name: "gamekit.tap".into(), bytes: std::sync::Arc::new(tape) };
    let mut spectrum = crate::zx_machine::BuiltIn::start(&run).unwrap();
    let entry = assembly.start().unwrap() as u16;
    spectrum.set_breakpoints([entry]);
    let mut frames = 0;
    while spectrum.stopped != Some(entry) && frames < 50 * 600 {
        spectrum.frame().unwrap();
        frames += 1;
    }
    assert_eq!(spectrum.stopped, Some(entry), "the loader starts the code");
    println!("the tape loads in {frames} frames of the emulator's fast loading");
    // The loading screen was in the screen when the code started.
    // (Its bottom two rows are the ROM's, where it reports the loading.)
    let on_screen: Vec<u8> = (0x4000u16..0x5B00).map(|a| spectrum.peek(a)).collect();
    let top = |bytes: &[u8]| -> Vec<u8> { (0..176).flat_map(|y| bytes[crate::zx_screen::row_offset(y)..][..32].to_vec()).chain(bytes[6144..6144 + 704].iter().copied()).collect() };
    // (And the three rows the ROM's "Bytes:" message lands on, which isn't the picture's.)
    let top = |bytes: &[u8]| -> Vec<u8> { top(bytes).into_iter().enumerate().filter(|(i, _)| !(768..1024).contains(i) && !(5632 + 96..5632 + 128).contains(i)).map(|(_, b)| b).collect() };
    let (want, got) = (top(&screen), top(&on_screen));
    let at = want.iter().zip(&got).position(|(a, b)| a != b);
    let wrong: Vec<usize> = want.iter().zip(&got).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).take(12).collect();
    for line in 22..27 {
        println!("line {line}: want {:02X?}\n         got  {:02X?}", &want[line * 32..line * 32 + 32], &got[line * 32..line * 32 + 32]);
    }
    println!("loading screen: differing bytes at {wrong:?}; bytes set in what's there: {}, in what was sent: {}", got.iter().filter(|b| **b != 0).count(), want.iter().filter(|b| **b != 0).count());
    assert!(at.is_none(), "the loading screen was shown: first difference at {at:?} of {} (bitmap bytes come first): want {:?}, got {:?}", want.len(), at.map(|i| want[i]), at.map(|i| got[i]));
    spectrum.set_breakpoints([]);
    spectrum.carry_on();
    for _ in 0..30 {
        spectrum.frame().unwrap();
    }
    let sprites = assembly.symbols["sprites"] as u16;
    assert_eq!(spectrum.peek(sprites + 1), 24, "the demo is running");
    assert_eq!(spectrum.screen_text()[21], "PROVING GROUND");
}

/// How long the work takes. Printed, for NOTES.md, and held to what the notes say.
#[test]
fn timings() {
    // The whole frame's work (drawing and a tick) and the drawing alone, in the running Spectrum with its contention.
    let mut totals = Vec::new();
    for bugs in [0usize, 4, 6, 8] {
        let mut run = Run::start(&demo_source(bugs));
        run.frames(30);
        let work = run.reached("frame_done", 3).expect("reached");
        let render = run.reached("after_render", 3).expect("reached");
        let slow = run.word("slow_frames");
        println!("player and {bugs} bugs: drawing done at T {render}, all the frame's work at T {work} of 69888, slow frames so far {slow}");
        totals.push((bugs, render, work, slow));
    }
    for (bugs, _, work, slow) in &totals {
        if *bugs <= 4 {
            assert!(*work < 69888 && *slow == 0, "{bugs} bugs fit in a 50 Hz frame");
        }
    }
    // Each routine alone, on a Z80 with no contention.
    let assembly = harness::assemble(&demo_source(0));
    let mut machine = harness::bare(&assembly);
    let sym = |name: &str| assembly.symbols[name] as u16;
    let prep = harness::call(&mut machine, &assembly, "prepare_sprites");
    println!("prepare_sprites (once, at start-up): {prep} T");
    let mut draw = Vec::new();
    for shift in [0u8, 1, 7] {
        machine.cpu.regs.set_reg_16(rustzx_z80::RegName16::IX, sym("sprites"));
        machine.bus.memory[usize::from(sym("sprites"))..][..8].copy_from_slice(&[3, 40 + shift, 60, 0, 0xFF, 0, 0, 0]);
        draw.push(harness::call(&mut machine, &assembly, "draw_sprite"));
    }
    println!("draw_sprite: shift 0 {} T, shift 1 {} T, shift 7 {} T (y not on a cell boundary)", draw[0], draw[1], draw[2]);
    machine.cpu.regs.set_reg_16(rustzx_z80::RegName16::IX, sym("sprites"));
    machine.bus.memory[usize::from(sym("sprites"))..][..8].copy_from_slice(&[3, 41, 61, 0, 6, 0, 0, 0]);
    machine.bus.memory[usize::from(sym("colour_mode"))] = 1;
    let coloured = harness::call(&mut machine, &assembly, "draw_sprite");
    println!("draw_sprite with its own colour: {coloured} T");
    machine.cpu.regs.set_reg_16(rustzx_z80::RegName16::BC, 61 * 256 + 41);
    let erase = harness::call(&mut machine, &assembly, "erase_footprint");
    machine.cpu.regs.set_reg_16(rustzx_z80::RegName16::BC, 64 * 256 + 40);
    let erase_small = harness::call(&mut machine, &assembly, "erase_footprint");
    println!("erase_footprint: 3x3 cells {erase} T, 2x2 cells {erase_small} T");
    machine.cpu.regs.set_reg_16(rustzx_z80::RegName16::BC, 5 * 256 + 5);
    let cell = harness::call(&mut machine, &assembly, "draw_cell");
    let room = harness::call(&mut machine, &assembly, "draw_room");
    println!("draw_cell: {cell} T; draw_room: {room} T");
    let input = harness::call(&mut machine, &assembly, "read_input");
    println!("read_input: {input} T");
    machine.bus.memory[usize::from(sym("fx_left"))] = 5;
    machine.bus.memory[usize::from(sym("fx_period"))] = 40;
    machine.bus.memory[usize::from(sym("fx_step"))] = 0;
    machine.bus.memory[usize::from(sym("fx_kind"))] = 0;
    let tone = harness::call(&mut machine, &assembly, "sound_frame");
    machine.bus.memory[usize::from(sym("fx_kind"))] = 1;
    let noise = harness::call(&mut machine, &assembly, "sound_frame");
    println!("sound_frame: tone {tone} T, noise {noise} T (a burst, while an effect plays)");
    machine.bus.memory[usize::from(sym("sprite_count"))] = 9;
    let sort = harness::call(&mut machine, &assembly, "sort_pass");
    println!("sort_pass with 9 sprites: {sort} T");
    assert!(draw[0] < 3000 && draw[2] < 3500 && erase < 4700, "per-sprite costs: draw {draw:?}, erase {erase}");
}

/// A picture of the demo running on the built-in Spectrum, written as a PNG (twice life size) to the folder named
/// by GAMEKIT_ZX_SHOT, when it's set: no window is opened, the emulator's own frame is saved.
#[test]
fn a_screenshot_of_the_demo() {
    let Ok(folder) = std::env::var("GAMEKIT_ZX_SHOT") else {
        return;
    };
    let mut run = Run::start(&demo_source(4));
    run.hold(ZXKey::P);
    run.frames(40);
    run.release(ZXKey::P);
    run.hold(ZXKey::Space);
    run.frames(3);
    run.release(ZXKey::Space);
    run.frames(60);
    let (w, h) = (crate::zx_machine::WIDTH, crate::zx_machine::HEIGHT);
    let picture = run.spectrum.picture().to_vec();
    let mut big = Vec::with_capacity(w * h * 16);
    for y in 0..h * 2 {
        for x in 0..w * 2 {
            big.extend_from_slice(&picture[((y / 2) * w + x / 2) * 4..][..4]);
        }
    }
    let path = std::path::Path::new(&folder).join("demo.png");
    let file = std::fs::File::create(&path).expect("a file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), (w * 2) as u32, (h * 2) as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a header").write_image_data(&big).expect("the picture");
    println!("screenshot: {}", path.display());
}

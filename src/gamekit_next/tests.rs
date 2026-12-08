//! The Next release on the test model of the Next's ports, on the built-in Spectrum: the same recorded plays as the 48K
//! release's agree with the reference tick for tick (the same Z80, through `game_tests::Twin`, with this release's
//! source), the tilemap, sprites and AY hold what the game's state says, a picture is drawn from them, and the
//! `.nex` has the header and the banks it should.

use super::export::*;
use crate::gamekit::game::*;
use crate::gamekit::sample::{room_from_art, sample};
use crate::gamekit::sim::{LEFT, RIGHT};
use crate::gamekit_zx::game_tests::{NEXT, Twin};
use crate::gamekit_zx::harness::{self, Run};

/// Each of the 48K release's plays that does not depend on the 48K's screen, run on the Next's source.
macro_rules! the_same_plays {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let _next = NextOn::set();
                crate::gamekit_zx::game_tests::$name();
            }
        )*
    };
}

/// The plays of the 48K release's tests run on the Next's source while this is alive; a test thread that is used again
/// afterwards goes back to the 48K's.
struct NextOn;

impl NextOn {
    fn set() -> NextOn {
        NEXT.set(true);
        NextOn
    }
}

impl Drop for NextOn {
    fn drop(&mut self) {
        NEXT.set(false);
    }
}

the_same_plays!(
    walking_and_standing_agree,
    jumps_of_every_preset_agree,
    falling_too_far_costs_a_life_and_the_room_starts_again,
    a_short_fall_is_survived,
    a_jump_off_a_ledge_falls_from_where_it_took_off_or_from_its_top,
    conveyors_ice_and_crumbling_floors_agree,
    collecting_everything_opens_the_exit_and_the_room_is_complete,
    an_enemy_kills_and_lives_run_out,
    changing_room_by_the_edges_agrees_both_ways,
    ladders_doors_and_keys_agree,
    abilities_as_values_agree,
    random_plays_agree_in_the_testbed_and_the_sample,
    a_long_random_play_of_the_sample_agrees_to_the_end,
    the_plays_reach_what_they_set_out_to,
    a_key_opens_every_door_by_a_rule,
    a_jetpack_with_fuel_agrees,
    a_power_up_makes_the_player_invincible_for_ten_seconds,
    a_counter_in_the_status_bar_and_a_message,
    chances_timers_and_a_room_completed_by_a_rule_agree,
    every_action_of_the_language_agrees,
    the_wrapping_ticks_of_every_rule_and_the_sample_with_extra_rules_agree,
);

fn next_twin(game: &Game) -> Twin {
    Twin::new_next(game)
}

/// A room of text: a floor, and whatever `put` adds.
fn small_game(extra: &[(usize, usize, &str)]) -> Game {
    let mut g = Game::new_platformer("Small");
    let mut rows = vec![" ".repeat(32); 20];
    rows[19] = "#".repeat(32);
    for (row, col, text) in extra {
        let mut chars: Vec<char> = rows[*row].chars().collect();
        for (i, c) in text.chars().enumerate() {
            chars[col + i] = c;
        }
        rows[*row] = chars.into_iter().collect();
    }
    let art: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut room = room_from_art(&g, "Small room", &art);
    room.start = (16, 136);
    g.rooms = vec![room];
    g
}

// ---------- The tilemap, the sprites, the AY ----------

#[test]
fn the_tilemap_holds_the_room_and_the_status_bar() {
    let g = sample();
    let mut t = next_twin(&g);
    t.play(&[(RIGHT, 30), (0, 5)]);
    t.run.frames(3);
    let bank = t.run.bank5();
    let map = t.run.bytes("map", 640);
    let attrs = t.run.bytes("tile_attr", 32);
    for row in 0..20 {
        for col in 0..32 {
            let at = ((row + 2) * 40 + col + 4) * 2;
            let kind = map[row * 32 + col];
            assert_eq!(bank[at], kind, "the tile at row {row}, column {col}");
            assert_eq!(bank[at + 1], attrs[usize::from(kind)], "its palette");
        }
    }
    // The margins are clear tiles (see-through to the colour behind, the border), the status bar is letters.
    assert_eq!(bank[0], 41);
    assert_eq!(bank[(30 * 40 + 39) * 2], 41);
    let text = t.run.next_text();
    assert!(text[20].starts_with("SCORE 00000"), "{:?}", text[20]);
    assert!(text[20].contains("LIVES 3"), "{:?}", text[20]);
    assert_eq!(text[21].trim_end(), "The Attic");
    assert!(text[22].starts_with("AIR"), "{:?}", text[22]);
    // The air bar: its length in pixels shows as whole cells and a part.
    let air = usize::from(t.run.byte("air"));
    let cells: Vec<u8> = (0..28).map(|i| bank[((22 + 2) * 40 + 4 + 4 + i) * 2]).collect();
    let lit: usize = cells.iter().map(|c| usize::from(c.saturating_sub(32).min(8))).sum();
    assert!(air > 0 && lit == air, "air {air}, bar {lit}");
}

#[test]
fn sprites_follow_the_game_and_face_either_way_by_a_mirror() {
    let g = small_game(&[]);
    let mut t = next_twin(&g);
    t.play(&[(RIGHT, 20)]);
    t.run.frames(2);
    let right = t.run.ports().attrs[0];
    let mut t = next_twin(&g);
    t.play(&[(LEFT, 12)]);
    t.run.frames(2);
    let left = t.run.ports().attrs[0];
    // The same pattern, mirrored by the attribute when it walks the other way.
    assert_eq!(right[3] & 0x80, 0x80, "visible");
    assert_eq!(right[3] & 0x3F, left[3] & 0x3F, "one pattern for both ways");
    assert_eq!(right[2] & 8, 0);
    assert_eq!(left[2] & 8, 8);
    // Where it is: the playfield's corner is at (32, 16) on the Next's screen.
    let table = t.run.sprite(0);
    let x = u16::from(table[1]) + 32;
    assert_eq!(left[0], x as u8);
    assert_eq!(u16::from(left[2] & 1), x >> 8);
    assert_eq!(left[1], table[2] + 16);
    // The actors are sprites too, and what is not shown is hidden.
    let g = sample();
    let mut t = next_twin(&g);
    t.play(&[(0, 5)]);
    t.run.frames(2);
    let count = usize::from(t.run.byte("sprite_count"));
    assert!(count >= 2);
    for n in 0..10 {
        let shown = n < count && t.run.sprite(n)[0] & 1 != 0;
        let a = t.run.ports().attrs[n];
        assert_eq!(a[3] & 0x80 != 0, shown, "sprite {n}");
        if shown {
            let table = t.run.sprite(n);
            assert_eq!(a[1], table[2] + 16, "sprite {n}'s y");
        }
    }
    // Frames that are another turned round share a pattern: the player's four walking frames need two.
    let pats = t.run.bytes("frame_pat", 6);
    assert_eq!(pats[2] & 0x3F, pats[0] & 0x3F, "standing facing left is standing facing right, turned (or the same, if it is symmetric)");
    assert_eq!(pats[3] & 0x3F, pats[1] & 0x3F);
    assert_eq!(pats[3] & 0x80, 0x80, "the walking frame is not symmetric: it is drawn mirrored");
}

#[test]
fn a_pickup_sounds_on_the_ay_and_the_chip_goes_quiet_again() {
    let g = small_game(&[(18, 6, "*"), (18, 27, "*")]);
    let mut t = next_twin(&g);
    assert_eq!(t.run.ports().ay_log.last(), Some(&(10, 0)), "quiet after start-up");
    let before = t.run.ports().ay_log.len();
    t.play(&[(RIGHT, 18)]);
    t.run.frames(1);
    // The pickup is gone from the tilemap as soon as it is from the map.
    assert_eq!(t.run.bank5()[((18 + 2) * 40 + 6 + 4) * 2], 0);
    let log: Vec<(u8, u8)> = t.run.ports().ay_log[before..].to_vec();
    assert!(log.contains(&(7, 0x3E)), "a tone on channel A: {log:?}");
    assert!(log.iter().any(|(r, v)| *r == 8 && *v == 13), "its volume: {log:?}");
    assert!(log.iter().any(|(r, v)| *r == 0 && *v == 150), "the first segment's period: {log:?}");
    t.run.frames(20);
    assert_eq!(t.run.ports().ay[8], 0, "the effect ends in silence");
    // A tone's period falls as the segment goes on (the pitch rises).
    let periods: Vec<u8> = log.iter().filter(|(r, _)| *r == 0).map(|(_, v)| *v).collect();
    assert!(periods.windows(2).take(2).all(|w| w[1] < w[0]), "{periods:?}");
}

#[test]
fn start_up_sets_the_next_up_as_the_release_says() {
    let g = small_game(&[]);
    let mut t = next_twin(&g);
    let p = t.run.ports();
    assert_eq!(p.regs[0x07], 3, "28 MHz");
    assert_eq!(p.regs[0x68] & 0x80, 0x80, "the ULA's picture is off");
    assert_eq!(p.regs[0x15] & 3, 3, "sprites shown, over the border");
    assert_eq!(p.regs[0x6B], 0x80, "the tilemap on, 40 columns, attributes in the map");
    assert_eq!(p.regs[0x6E], 0x40);
    assert_eq!(p.regs[0x6F], 0x4A);
    assert_eq!(p.regs[0x4A], 0, "the border colour behind the tilemap");
    // The tilemap's palette is the export's, and the letters' palettes are their inks.
    assert_eq!(p.tile_palette[(8 + 6) * 16 + 1] >> 1, 0xFC, "yellow letters (ink 6)");
    assert_eq!(p.tile_palette[(8 + 6) * 16], 0, "on black");
    let (picture, problems) = t.run.next_picture();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(picture.len(), 320 * 256 * 4);
}

#[test]
fn the_border_flash_changes_the_colour_behind_the_tilemap_and_puts_it_back() {
    let g = crate::gamekit_zx::game_tests::with_rules(small_game(&[]), "game\n  when the game starts: flash the border colour 2\n");
    let mut t = next_twin(&g);
    assert!(t.run.ports().reg_log.contains(&(0x4A, 0xE0)), "red behind the tilemap");
    t.run.frames(14);
    assert_eq!(t.run.ports().regs[0x4A], 0, "black again");
}

#[test]
fn the_picture_shows_the_room_the_sprites_and_the_border() {
    let g = sample();
    let mut t = next_twin(&g);
    t.play(&[(RIGHT, 30), (0, 3)]);
    t.run.frames(3);
    let (rgba, problems) = t.run.next_picture();
    assert!(problems.is_empty(), "{problems:?}");
    let at = |x: usize, y: usize| [rgba[(y * 320 + x) * 4], rgba[(y * 320 + x) * 4 + 1], rgba[(y * 320 + x) * 4 + 2]];
    // The margin is the colour behind (black); the floor row of the first room is solid tiles at y = (19 + 2) x 8.
    assert_eq!(at(2, 2), [0, 0, 0]);
    let floor: Vec<[u8; 3]> = (0..8).flat_map(|x| (0..8).map(move |y| (x, y))).map(|(x, y)| at(40 + x, 168 + y)).collect();
    assert!(floor.iter().any(|c| *c != [0, 0, 0]), "the floor shows");
    // The player is where its sprite says: some pixel of its box is not what the tile under it is.
    let player = t.run.sprite(0);
    let (px, py) = (usize::from(player[1]) + 32, usize::from(player[2]) + 16);
    let yellow = (0..16).flat_map(|x| (0..16).map(move |y| (x, y))).filter(|(x, y)| at(px + x, py + y)[0] > 200 && at(px + x, py + y)[1] > 150 && at(px + x, py + y)[2] < 120).count();
    assert!(yellow > 40, "the player's pixels: {yellow}");
    // Switching the sprites off hides them (the model draws what the release asked for).
    t.run.ports().regs[0x15] = 0;
    let (without, _) = t.run.next_picture();
    assert_ne!(without, rgba);
}

// ---------- The export ----------

#[test]
fn the_nex_has_its_header_banks_and_entry() {
    let (nex, export) = build_nex(&sample(), None, "sample").expect("a .nex");
    assert!(export.warnings.is_empty(), "{:?}", export.warnings);
    let assembly = harness::assemble(&export.source);
    assert!(assembly.ok(), "{:?}", harness::problems(&assembly));
    assert_eq!(&nex[0..8], b"NextV1.2");
    let entry = assembly.symbols["entry_point"] as u16;
    assert_eq!(u16::from_le_bytes([nex[14], nex[15]]), entry, "the entry point is where the code begins");
    assert_eq!(u16::from_le_bytes([nex[12], nex[13]]), 0xFD00, "the stack");
    assert_eq!(nex[139], 0, "bank 0 is mapped at $C000 on entry");
    let banks: Vec<usize> = (0..112).filter(|b| nex[18 + b] != 0).collect();
    assert_eq!(usize::from(nex[9]), banks.len(), "the bank count");
    assert!(banks.contains(&2) && !banks.contains(&5), "the code is in bank 2 (and 0 if it passes $C000): {banks:?}");
    assert_eq!(nex.len(), 512 + 16384 * banks.len(), "the file is its header and the banks");
    // Bank 2 is $8000 to $BFFF as assembled, and comes first (bank 5 is absent).
    let image = assembly.image(0x8000, assembly.highest().unwrap().min(0xBFFF));
    assert_eq!(&nex[512..512 + image.len()], &image[..], "bank 2");
    assert_eq!(nex[512 + (entry as usize - 0x8000)], 0xF3, "the code starts with DI");
    let top = assembly.highest().unwrap();
    assert_eq!(banks.contains(&0), top >= 0xC000, "bank 0 only when the code runs past $C000");
    // The workspace is beyond the file and inside the memory map.
    assert!(assembly.symbols["vars_end"] < 0xFB00);
}

#[test]
fn the_source_the_person_keeps_is_the_games_and_the_layers() {
    let export = export(&sample(), None).unwrap();
    for needle in ["DEVICE  ZXSPECTRUMNEXT", "SAVENEX OPEN \"game.nex\",entry_point,STACK_TOP", "tile_palette:", "frame_pat:", "patterns:", "effect_table:", "gk_step:", "rule_code:", "Tinker's Loft", "the ZX Spectrum Next release"] {
        assert!(export.source.contains(needle), "{needle}");
    }
    // The game's Z80 is the 48K release's, not a copy of it: the same text.
    assert!(export.source.contains(crate::gamekit_zx::GAME));
    assert!(export.source.contains(crate::gamekit_zx::FRAME));
    assert!(!export.source.contains("shifted"), "no pre-shifted sprites");
    // No Z80N opcode is needed: nothing in it names one.
    for name in ["nextreg ", "mirror", "ldirx", "ldws", "swapnib"] {
        assert!(!export.source.to_lowercase().lines().any(|l| l.trim_start().starts_with(name)), "{name}");
    }
}

#[test]
fn a_mirrored_frame_is_stored_once_and_a_repeat_too() {
    let a: [u8; 256] = std::array::from_fn(|i| (i % 7) as u8);
    let (patterns, map) = patterns_of(&[a, a, mirror_pattern(&a), [3; 256]]);
    assert_eq!(patterns.len(), 2);
    assert_eq!(map, vec![0, 0, 0x80, 1]);
}

#[test]
fn the_games_limits_are_checked_and_what_cannot_be_taken_is_said() {
    let mut g = sample();
    while g.kinds.len() <= MAX_KINDS_NEXT {
        g.kinds.push(TileKind::new("Extra", "q", [10, 20, 30], Block::None));
    }
    assert!(export(&g, None).is_err());
    let mut g = sample();
    g.rooms[0].actors.clear();
    assert!(export(&g, None).unwrap().warnings.is_empty());
    // Rules the Z80 can't do exactly are reported with the Next's name.
    let g2 = crate::gamekit_zx::game_tests::with_rules(sample(), "game\n  when the game starts: player's walk speed is 300\n");
    let w = export(&g2, None).unwrap().warnings;
    assert!(w.iter().any(|m| m.contains("Next release holds an ability")), "{w:?}");
    assert!(w.iter().all(|m| !m.contains("48K")), "{w:?}");
}

#[test]
fn the_releases_own_pictures_are_used_and_play_the_same() {
    let dir = std::env::temp_dir().join(format!("limoniter-gamekit-next-look-{}", std::process::id()));
    let mut g = sample();
    crate::gamekit::sample::write_sample_next_look(&mut g, &dir).expect("the look is written");
    let made = export(&g, Some(&dir)).unwrap();
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    let plain = export(&sample(), None).unwrap();
    assert_ne!(made.source, plain.source, "the pictures change the tables");
    // The sample's pickup (kind 8) is the diamond in its colour, in 4 bits a pixel.
    let tiles = tiles_of(&g, g.release("ZX Spectrum Next"), Some(&dir), &mut Vec::new());
    let diamond = &tiles.gfx[usize::from(K_PICKUP) * 32..][..32];
    assert!(diamond.iter().any(|b| *b == 0x88 || *b >> 4 == 8 || *b & 15 == 8), "the diamond's colour index: {diamond:?}");
    // It plays as the plain look does, tick for tick, and a picture can be drawn.
    let mut twin = Twin::from_run(&g, Run::start_next(&made.source));
    for input in crate::gamekit_zx::game_tests::random_play(31, 500) {
        twin.tick(input);
    }
    twin.run.frames(3);
    let (_, problems) = twin.run.next_picture();
    assert!(problems.is_empty());
    // The sprites' pictures are the Next ones: coloured, not one ink: more than two colours in the player's pattern.
    let frames: std::collections::HashSet<u8> = twin.run.ports().patterns[..256].iter().copied().collect();
    assert!(frames.len() >= 3, "{frames:?}");
    // A picture that isn't 16 high says so and falls back to the plain look; a Spectrum tile map isn't a Next one.
    std::fs::write(dir.join("sample-next-walker.png"), crate::paint::files::rgba_png(20, 5, &vec![255u8; 400]).unwrap()).unwrap();
    for r in g.releases.iter_mut().filter(|r| r.machine == "ZX Spectrum Next") {
        r.tiles = Some("sample-zx.ltm".into());
    }
    crate::gamekit::sample::write_sample_look(&mut g.clone(), &dir).unwrap();
    let broken = export(&g, Some(&dir)).unwrap();
    assert_eq!(broken.warnings.len(), 2, "{:?}", broken.warnings);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_48k_pictures_are_converted_when_the_next_has_none() {
    let dir = std::env::temp_dir().join(format!("limoniter-gamekit-next-conv-{}", std::process::id()));
    let mut g = sample();
    crate::gamekit::sample::write_sample_look(&mut g, &dir).expect("the 48K look is written");
    let made = export(&g, Some(&dir)).unwrap();
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    let plain = export(&sample(), None).unwrap();
    assert_ne!(made.source, plain.source, "the 48K's pictures are used");
    let mut twin = Twin::from_run(&g, Run::start_next(&made.source));
    for input in crate::gamekit_zx::game_tests::random_play(5, 300) {
        twin.tick(input);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- A picture of the sample game ----------

fn write_png(path: &std::path::Path, rgba: &[u8], width: usize, height: usize, scale: usize) {
    let mut big = Vec::with_capacity(rgba.len() * scale * scale);
    for y in 0..height * scale {
        for x in 0..width * scale {
            big.extend_from_slice(&rgba[((y / scale) * width + x / scale) * 4..][..4]);
        }
    }
    let file = std::fs::File::create(path).expect("a file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), (width * scale) as u32, (height * scale) as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a header").write_image_data(&big).expect("the picture");
}

/// A picture of the sample game's Next release, when GAMEKIT_NEXT_SHOT names a folder: 320 x 256, and twice that.
#[test]
fn a_screenshot_of_the_sample_games_next_release() {
    let Ok(folder) = std::env::var("GAMEKIT_NEXT_SHOT") else {
        return;
    };
    let folder = std::path::Path::new(&folder);
    std::fs::create_dir_all(folder).expect("the folder");
    let mut g = sample();
    let look = folder.join("look");
    crate::gamekit::sample::write_sample_next_look(&mut g, &look).expect("the look is written");
    let made = export(&g, Some(&look)).unwrap();
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    let mut run = Run::start_next(&made.source);
    run.hold(rustzx_core::zx::keys::ZXKey::P);
    run.frames(60);
    run.release(rustzx_core::zx::keys::ZXKey::P);
    run.frames(10);
    let (rgba, problems) = run.next_picture();
    assert!(problems.is_empty(), "{problems:?}");
    write_png(&folder.join("sample-next-320x256.png"), &rgba, 320, 256, 1);
    write_png(&folder.join("sample-next.png"), &rgba, 320, 256, 2);
    let (nex, _) = build_nex(&g, Some(&look), "sample-next").expect("a .nex");
    std::fs::write(folder.join("sample-next.nex"), nex).expect("the .nex");
    println!("screenshot: {}", folder.join("sample-next.png").display());
}

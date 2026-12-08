//! An original example game: three rooms for the designer to open and the tests to play. Its rooms are drawn here
//! as text, one character a tile kind of a new game (see `Game::new_platformer`).

use super::game::*;
use super::rules::{Action, Event, Heading, Rule};

/// A room drawn as text: up to 20 rows of up to 32 characters, a character being a tile kind's symbol.
pub fn room_from_art(g: &Game, name: &str, art: &[&str]) -> Room {
    let mut room = Room::new(name);
    for (row, line) in art.iter().take(ROOM_H).enumerate() {
        for (col, c) in line.chars().take(ROOM_W).enumerate() {
            let kind = g.kinds.iter().position(|k| k.symbol.starts_with(c)).unwrap_or(0);
            room.set(col, row, kind as u8);
        }
    }
    room
}

/// Where an actor of a kind stands with its feet on a floor's top row's edge: x in pixels, the floor's row.
fn on_floor(g: &Game, kind: u8, x: i16, floor_row: i16) -> Actor {
    let h = i16::from(g.actor_kinds[usize::from(kind)].h);
    Actor { kind, x, y: floor_row * 8 - h, x2: x, y2: floor_row * 8 - h }
}

pub fn sample() -> Game {
    let mut g = Game::new_platformer("Tinker's Loft");
    let mut walls = vec![String::from("################################")];
    walls.extend((1..19).map(|_| format!("#{}#", " ".repeat(30))));
    walls.push(String::from("################################"));
    let walls: Vec<&str> = walls.iter().map(String::as_str).collect();
    let mut room = room_from_art(&g, "The Attic", &walls);
    // Steps up, each two rows (16 pixels) above the one before, with a pickup above each.
    for (row, first, last) in [(17, 9, 15), (15, 15, 21), (13, 24, 30), (11, 14, 21), (9, 4, 11)] {
        for c in first..=last {
            room.set(c, row, K_PLATFORM);
        }
        room.set((first + last) / 2, row - 1, K_PICKUP);
    }
    room.set(6, 8, K_EXIT);
    room.set(29, 18, K_PICKUP);
    room.set(20, 18, K_DEADLY);
    room.set(21, 18, K_DEADLY);
    room.start = (16, 136);
    room.next = Some(1);
    let mut w = on_floor(&g, 0, 100, 19);
    w.x2 = 190;
    room.actors.push(w);
    g.rooms = vec![room];
    let cog = [
        "################################",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                 k            #",
        "#              =======         #",
        "#          *                   #",
        "#       ~~~~~~             D    ",
        "# *  *                     D  E ",
        "#########>>>>>>>>###############",
    ];
    let mut room = room_from_art(&g, "Cog Walk", &cog);
    room.start = (16, 136);
    room.next = Some(2);
    room.exits[1] = Some(2);
    room.actors.push(on_floor(&g, 1, 190, 19));
    // A lift: the way up to the platform and the key without the crumbling floor. It goes up and down between its two
    // points; its rule is the same one an enemy's patrol is.
    let mut lift = ActorKind::new("Lift", "=", [200, 200, 90]);
    lift.w = 16;
    lift.h = 4;
    lift.lift = true;
    lift.rules = vec![Rule::new(Event::Every(2), Vec::new(), vec![Action::Move { by: 1, heading: Heading::Between, floor: false }])];
    g.actor_kinds.push(lift);
    let lift_kind = (g.actor_kinds.len() - 1) as u8;
    room.actors.push(Actor { kind: lift_kind, x: 192, y: 144, x2: 192, y2: 104 });
    g.rooms.push(room);
    let ice = [
        "################################",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "#                              #",
        "        *      *      *      E #",
        "     ^^                    ^^  #",
        "#####____________________#######",
    ];
    let mut room = room_from_art(&g, "Ice House", &ice);
    room.start = (16, 136);
    room.exits[0] = Some(1);
    let mut w = on_floor(&g, 0, 70, 19);
    w.x2 = 130;
    room.actors.push(w);
    g.rooms.push(room);
    g
}

/// A starting tile map for a release to draw over in Paint: one 8x8 tile for each tile kind (tile n is kind n), in
/// the Spectrum's colours, and the first room laid out in it so there's something to see.
pub fn starter_tile_map(g: &Game) -> crate::tile_map::Project {
    use crate::tile_map::{Mode, Project};
    let mut p = Project::new(Mode::Spectrum, (1, 1), (ROOM_W, ROOM_H));
    for (n, kind) in g.kinds.iter().enumerate().skip(1) {
        let mut pixels = [0u8; 64];
        for (i, px) in pixels.iter_mut().enumerate() {
            let (x, y) = ((i % 8) as i32, (i / 8) as i32);
            let on = if kind.climb {
                x == 1 || x == 6 || y % 4 == 0
            } else if kind.block == Block::Platform {
                y < 3
            } else if kind.block == Block::Solid {
                !(y % 4 == 3 || (x + (y / 4 % 2) * 4) % 8 == 0)
            } else {
                (2 * x - 7).abs() + (2 * y - 7).abs() <= 7
            };
            *px = u8::from(on);
        }
        let [r, gr, b] = kind.colour;
        let ink = u8::from(b > 127) | (u8::from(r > 127) << 1) | (u8::from(gr > 127) << 2);
        let bright = if r.max(gr).max(b) > 200 { 64 } else { 0 };
        if let Some(c) = p.chars.get_mut(n) {
            c.pixels = pixels;
            c.colours = [ink | bright, 0, 0];
        }
        if let Some(t) = p.tiles.get_mut(n) {
            t.name = kind.name.clone();
        }
    }
    if let Some(layer) = p.layers.first_mut() {
        layer.cells = g.rooms[0].cells.iter().map(|k| u16::from(*k)).collect();
    }
    p
}

// ---------- The sample's own look for the Spectrum release ----------

/// Eight rows of eight, `#` being ink.
fn tile_picture(rows: [&str; 8]) -> [u8; 64] {
    let mut p = [0u8; 64];
    for (y, row) in rows.iter().enumerate() {
        for (x, c) in row.chars().take(8).enumerate() {
            p[y * 8 + x] = u8::from(c == '#');
        }
    }
    p
}

/// The pictures of the sample's tile kinds, in the Spectrum's tile map: drawn here by hand, over the starter map.
pub fn sample_tile_map(g: &Game) -> crate::tile_map::Project {
    let mut p = starter_tile_map(g);
    let pictures: [(u8, [&str; 8]); 11] = [
        (K_SOLID, ["########", "#...#...", "#...#...", "########", "...#...#", "...#...#", "########", "........"]),
        (K_PLATFORM, ["########", "########", ".#..#..#", "........", "........", "........", "........", "........"]),
        (K_LADDER, ["#......#", "########", "#......#", "#......#", "########", "#......#", "#......#", "########"]),
        (K_CONVEYOR_LEFT, ["........", "########", "#.#.#.#.", ".#.#.#.#", "########", "........", "........", "........"]),
        (K_CONVEYOR_RIGHT, ["........", "########", ".#.#.#.#", "#.#.#.#.", "########", "........", "........", "........"]),
        (K_CRUMBLING, ["########", "#.##.##.", ".#..#..#", "########", "..#..#..", ".#..#.#.", "#..#..#.", "........"]),
        (K_DEADLY, ["........", "........", "#..#..#.", "#..#..#.", "##.##.##", "########", "########", "########"]),
        (K_PICKUP, ["...##...", "..####..", ".######.", "########", ".######.", "..####..", "...##...", "........"]),
        (K_KEY, ["..###...", ".#...#..", ".#...#..", "..###...", "...#....", "...##...", "...#....", "...##..."]),
        (K_DOOR, ["########", "#......#", "#.####.#", "#.#..#.#", "#.#.##.#", "#.####.#", "#......#", "########"]),
        (K_EXIT, ["..####..", ".#....#.", "#......#", "#.####.#", "#.#..#.#", "#.#..#.#", "#.#..#.#", "########"]),
    ];
    for (kind, rows) in pictures {
        if let Some(c) = p.chars.get_mut(usize::from(kind)) {
            c.pixels = tile_picture(rows);
        }
    }
    if let Some(c) = p.chars.get_mut(usize::from(K_ICE)) {
        c.pixels = tile_picture(["........", "#.#.#.#.", ".#.#.#.#", "########", "#.#.#.#.", "........", "########", "........"]);
    }
    p
}

const LOOK_STAND: [&str; 16] = [
    "......xxxx......",
    ".....xxxxxx.....",
    ".....xxxxxxx....",
    ".....xx.xxxx....",
    ".....xxxxxx.....",
    "......xxxx......",
    ".....xxxxxx.....",
    "....xxxxxxxx....",
    "...xx.xxxx.xx...",
    "...xx.xxxx.xx...",
    "...xx.xxxx.xx...",
    ".....xxxxxx.....",
    ".....xx..xx.....",
    ".....xx..xx.....",
    "....xxx..xxx....",
    "....xxx..xxx....",
];
const LOOK_WALK: [&str; 16] = [
    "......xxxx......",
    ".....xxxxxx.....",
    ".....xxxxxxx....",
    ".....xx.xxxx....",
    ".....xxxxxx.....",
    "......xxxx......",
    ".....xxxxxx.....",
    "....xxxxxxxx....",
    "...xx.xxxx.xx...",
    "..xx..xxxx..xx..",
    "...xx.xxxx.xx...",
    ".....xxxxxx.....",
    "....xx....xx....",
    "...xx......xx...",
    "...xx......xxx..",
    "..xxx.......xx..",
];
const LOOK_CLIMB_A: [&str; 16] = [
    "..x...xxxx...x..",
    "..x..xxxxxx..x..",
    "..xx.xxxxxxx.x..",
    "...xxxx.xxxxxx..",
    "....xxxxxxxx....",
    ".....xxxxxx.....",
    ".....xxxxxx.....",
    "....xxxxxxxx....",
    "....xxxxxxxx....",
    ".....xxxxxx.....",
    ".....xxxxxx.....",
    ".....xxxxxx.....",
    ".....xx..xx.....",
    ".....xx..xx.....",
    "....xxx...xx....",
    "....xx....xxx...",
];
const LOOK_WALKER_A: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "....xxxxxxxx....",
    "...xxxxxxxxxx...",
    "..xxx.xxxx.xxx..",
    "..xxx.xxxx.xxx..",
    "..xxxxxxxxxxxx..",
    "...xxxxxxxxxx...",
    "....xxxxxxxx....",
    "...xx.x..x.xx...",
    "..xx..x..x..xx..",
    "..x...x..x...x..",
    "................",
];
const LOOK_HUNTER_A: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "......xxxx......",
    "....xxxxxxxx....",
    "...xxxxxxxxxx...",
    "..xxxx.xx.xxxx..",
    "..xxxx.xx.xxxx..",
    "..xxxxxxxxxxxx..",
    "..xx.xxxxxx.xx..",
    "..x..xxxxxx..x..",
    "......x..x......",
    ".....xx..xx.....",
    "....xx....xx....",
    "................",
];
const LOOK_SPIKE: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "......x..x......",
    ".....xxx.xxx....",
    "....xxxxxxxxx...",
    "...xxxxxxxxxxx..",
    "..xxxxxxxxxxxxx.",
    "..xxxxxxxxxxxxx.",
    ".xxxxxxxxxxxxxxx",
    ".xxxxxxxxxxxxxxx",
    "xxxxxxxxxxxxxxxx",
];

/// A strip of 16 by 16 frames as a PNG: `x` white, anything else clear.
fn strip_png(frames: &[Vec<String>]) -> Vec<u8> {
    let (w, h) = (frames.len() * 16, 16);
    let mut rgba = vec![0u8; w * h * 4];
    for (f, rows) in frames.iter().enumerate() {
        for (y, row) in rows.iter().enumerate().take(16) {
            for (x, c) in row.chars().enumerate().take(16) {
                if c == 'x' {
                    let at = (y * w + f * 16 + x) * 4;
                    rgba[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
    crate::paint::files::rgba_png(w, h, &rgba).unwrap_or_default()
}

fn frame_of(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|r| (*r).to_string()).collect()
}

fn flipped(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|r| r.chars().rev().collect()).collect()
}

/// The sample's Spectrum look as files: the player's six frames (standing and walking right and left, two climbing),
/// then two frames of each kind of actor, as PNG strips with the clear places see-through.
pub fn sample_sprites() -> Vec<(String, Vec<u8>)> {
    let player = [frame_of(&LOOK_STAND), frame_of(&LOOK_WALK), flipped(&LOOK_STAND), flipped(&LOOK_WALK), frame_of(&LOOK_CLIMB_A), flipped(&LOOK_CLIMB_A)];
    let walker_b: Vec<String> = LOOK_WALKER_A.iter().enumerate().map(|(i, r)| if i >= 12 { r.chars().rev().collect() } else { (*r).to_string() }).collect();
    let hunter_b: Vec<String> = LOOK_HUNTER_A.iter().enumerate().map(|(i, r)| if i >= 12 { r.chars().rev().collect() } else { (*r).to_string() }).collect();
    vec![
        ("sample-player.png".into(), strip_png(&player)),
        ("sample-walker.png".into(), strip_png(&[frame_of(&LOOK_WALKER_A), walker_b])),
        ("sample-hunter.png".into(), strip_png(&[frame_of(&LOOK_HUNTER_A), hunter_b])),
        ("sample-spike.png".into(), strip_png(&[frame_of(&LOOK_SPIKE)])),
    ]
}

/// Writes the sample's Spectrum look into a folder (its tile map and sprite pictures) and gives the game's Spectrum
/// release those files.
pub fn write_sample_look(g: &mut Game, folder: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    std::fs::write(folder.join("sample-zx.ltm"), sample_tile_map(g).to_text()).map_err(|e| e.to_string())?;
    let sprites = sample_sprites();
    for (name, bytes) in &sprites {
        std::fs::write(folder.join(name), bytes).map_err(|e| e.to_string())?;
    }
    if let Some(r) = g.releases.iter_mut().find(|r| r.machine == "ZX Spectrum 48K") {
        r.tiles = Some("sample-zx.ltm".into());
        r.sprites = sprites.into_iter().map(|(n, _)| n).collect();
    }
    Ok(())
}

/// A tile map for the Next (4 bits a pixel) from a Spectrum one's shapes, each kind in its own colour: the palette's
/// colour 0 is black, colours 1 to 14 are the kinds' (kinds past the fourteenth share them), and 15 is left, as it is
/// see-through on the Next.
fn next_tile_map_from(g: &Game, shapes: &crate::tile_map::Project) -> crate::tile_map::Project {
    use crate::tile_map::{Layout, Mode, Project};
    let mut p = Project::new(Mode::Bits(4, Layout::Chunky), (1, 1), (ROOM_W, ROOM_H));
    let mut palette = vec![[0u8; 3]; 16];
    for (n, kind) in g.kinds.iter().enumerate().skip(1) {
        let index = (1 + (n - 1) % 14) as u8;
        palette[usize::from(index)] = kind.colour;
        if let (Some(c), Some(s)) = (p.chars.get_mut(n), shapes.chars.get(n)) {
            c.pixels = s.pixels.map(|v| if v != 0 { index } else { 0 });
        }
        if let Some(t) = p.tiles.get_mut(n) {
            t.name = kind.name.clone();
        }
    }
    p.palette = palette;
    if let Some(layer) = p.layers.first_mut() {
        layer.cells = g.rooms[0].cells.iter().map(|k| u16::from(*k)).collect();
    }
    p
}

/// The sample's tile pictures for the Next: the Spectrum look's shapes, in colour.
pub fn sample_next_tile_map(g: &Game) -> crate::tile_map::Project {
    next_tile_map_from(g, &sample_tile_map(g))
}

/// A starting tile map for the Next release, as the Spectrum's starter is for its: a shape for each kind in its colour.
pub fn starter_next_tile_map(g: &Game) -> crate::tile_map::Project {
    next_tile_map_from(g, &starter_tile_map(g))
}

/// The sample's sprites for the Next: the same frames as the Spectrum's, in colour.
pub fn sample_next_sprites(g: &Game) -> Vec<(String, Vec<u8>)> {
    let colour_of = |name: &str, fallback: [u8; 3]| g.actor_kinds.iter().find(|k| k.name == name).map_or(fallback, |k| k.colour);
    let player = [frame_of(&LOOK_STAND), frame_of(&LOOK_WALK), flipped(&LOOK_STAND), flipped(&LOOK_WALK), frame_of(&LOOK_CLIMB_A), flipped(&LOOK_CLIMB_A)];
    let leg_swap = |rows: &[&str; 16]| -> Vec<String> { rows.iter().enumerate().map(|(i, r)| if i >= 12 { r.chars().rev().collect() } else { (*r).to_string() }).collect() };
    let tinted = |frames: &[Vec<String>], rgb: [u8; 3]| strip_png_coloured(frames, rgb);
    vec![
        ("sample-next-player.png".into(), tinted(&player, [250, 220, 90])),
        ("sample-next-walker.png".into(), tinted(&[frame_of(&LOOK_WALKER_A), leg_swap(&LOOK_WALKER_A)], colour_of("Walker", [230, 90, 160]))),
        ("sample-next-hunter.png".into(), tinted(&[frame_of(&LOOK_HUNTER_A), leg_swap(&LOOK_HUNTER_A)], colour_of("Hunter", [230, 150, 60]))),
        ("sample-next-spike.png".into(), tinted(&[frame_of(&LOOK_SPIKE)], colour_of("Spike", [220, 60, 60]))),
    ]
}

/// The Next's own colour nearest to a colour, as RGB: a picture in these is held exactly by the Next's palettes.
fn next_exact(rgb: [u8; 3]) -> [u8; 3] {
    let near = (0..=255u8).map(crate::pixel_editor::next_colour).min_by_key(|c| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(c.r(), rgb[0]) + d(c.g(), rgb[1]) + d(c.b(), rgb[2])
    });
    near.map_or(rgb, |c| [c.r(), c.g(), c.b()])
}

fn strip_png_coloured(frames: &[Vec<String>], rgb: [u8; 3]) -> Vec<u8> {
    let (w, h) = (frames.len() * 16, 16);
    let mut rgba = vec![0u8; w * h * 4];
    for (f, rows) in frames.iter().enumerate() {
        for (y, row) in rows.iter().enumerate().take(16) {
            for (x, c) in row.chars().enumerate().take(16) {
                if c == 'x' {
                    // A lighter edge on the top and left of the shape, as a Next picture would be shaded.
                    let lit = |dx: usize, dy: usize| rows.get(y.wrapping_sub(dy)).and_then(|r| r.chars().nth(x.wrapping_sub(dx))) != Some('x');
                    let shade = if lit(0, 1) || lit(1, 0) { 1.0 } else { 0.78 };
                    let at = (y * w + f * 16 + x) * 4;
                    rgba[at..at + 3].copy_from_slice(&next_exact(rgb.map(|v| (f32::from(v) * shade).min(255.0) as u8)));
                    rgba[at + 3] = 255;
                }
            }
        }
    }
    crate::paint::files::rgba_png(w, h, &rgba).unwrap_or_default()
}

/// Writes the sample's Next look into a folder (a tile map of 4 bits a pixel and coloured sprite pictures) and gives
/// the game's Next release those files.
pub fn write_sample_next_look(g: &mut Game, folder: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    std::fs::write(folder.join("sample-next.ltm"), sample_next_tile_map(g).to_text()).map_err(|e| e.to_string())?;
    let sprites = sample_next_sprites(g);
    for (name, bytes) in &sprites {
        std::fs::write(folder.join(name), bytes).map_err(|e| e.to_string())?;
    }
    if let Some(r) = g.releases.iter_mut().find(|r| r.machine == "ZX Spectrum Next") {
        r.tiles = Some("sample-next.ltm".into());
        r.sprites = sprites.into_iter().map(|(n, _)| n).collect();
    }
    Ok(())
}

//! The tables the Z80 layer reads, as the designer's export will write them in milestone 1c (DATA.md describes
//! every one), and the demo's own test art: tiles, a room, two sprites and four effects, all drawn for this kit.

use std::fmt::Write;

pub const TILE_SLOTS: usize = 32;
pub const MAP_COLUMNS: usize = 32;
pub const MAP_ROWS: usize = 20;

/// A sprite frame: 16 rows of 16 characters. `x` is a pixel in the sprite's ink, `o` an opaque pixel in the cell's
/// paper (the mask holds it, the picture doesn't), `.` lets the background through.
pub type Frame = [&'static str; 16];

/// One piece of an effect: for `frames` frames, a tone (kind 0) or noise (kind 1) at `period`, which moves by
/// `step` each frame.
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub frames: u8,
    pub period: u8,
    pub step: i8,
    pub kind: u8,
}

/// The data a game gives the layer.
#[derive(Clone, Debug)]
pub struct Art {
    /// Up to 32 tiles: eight rows of eight characters (`#` set, `.` clear) and the attribute.
    pub tiles: Vec<([&'static str; 8], u8)>,
    /// 32 x 20 tile numbers, row by row.
    pub map: Vec<u8>,
    pub frames: Vec<Frame>,
    pub effects: Vec<Vec<Segment>>,
    pub room_title: String,
}

fn row_byte(text: &str) -> u8 {
    text.chars().take(8).enumerate().fold(0, |byte, (i, c)| if c == '#' { byte | 0x80 >> i } else { byte })
}

impl Art {
    /// Each sprite frame as the sheet has it: per row, the picture's two bytes, then the mask's two (1 where the
    /// background shows).
    pub fn frame_bytes(frame: &Frame) -> Vec<u8> {
        rows_bytes(frame)
    }

    /// The tile pictures and colours as the tables hold them: 32 x 8 bytes, 32 attributes.
    pub fn tile_tables(&self) -> (Vec<u8>, Vec<u8>) {
        let mut gfx = vec![0u8; TILE_SLOTS * 8];
        let mut attrs = vec![7u8; TILE_SLOTS];
        for (n, (rows, attr)) in self.tiles.iter().enumerate().take(TILE_SLOTS) {
            for (r, text) in rows.iter().enumerate() {
                gfx[n * 8 + r] = row_byte(text);
            }
            attrs[n] = *attr;
        }
        (gfx, attrs)
    }

    /// The effects as the table holds them: a word for each (its address), then each one's segments, ended by 0.
    pub(super) fn effect_text(&self) -> String {
        let mut out = String::from("effect_table:\n");
        if self.effects.is_empty() {
            out.push_str("        dw      effect_none\neffect_none:    db      0\n");
            return out;
        }
        for n in 0..self.effects.len() {
            let _ = writeln!(out, "        dw      effect_{n}");
        }
        for (n, segments) in self.effects.iter().enumerate() {
            let _ = writeln!(out, "effect_{n}:");
            for s in segments {
                let _ = writeln!(out, "        db      {}, {}, {}, {}", s.frames, s.period, s.step as u8, s.kind);
            }
            out.push_str("        db      0\n");
        }
        out
    }

    /// The tables as Z80 source: `tile_gfx` and `tile_attr` first (so they're at $8000 and $8100), `room_map`,
    /// `frame_src` and FRAME_COUNT, the effects, and the room's name.
    pub fn assembly(&self) -> String {
        let (gfx, attrs) = self.tile_tables();
        let mut out = String::from("\n; ---- the data tables (DATA.md) ----\n\ntile_gfx:\n");
        for (n, chunk) in gfx.chunks(8).enumerate() {
            let list: Vec<String> = chunk.iter().map(|b| format!("${b:02X}")).collect();
            let _ = writeln!(out, "        db      {}                      ; tile {n}", list.join(","));
        }
        out.push_str("tile_attr:\n");
        for chunk in attrs.chunks(8) {
            let list: Vec<String> = chunk.iter().map(|b| format!("${b:02X}")).collect();
            let _ = writeln!(out, "        db      {}", list.join(","));
        }
        out.push_str("room_map:\n");
        for row in self.map.chunks(MAP_COLUMNS) {
            let list: Vec<String> = row.iter().map(|b| b.to_string()).collect();
            let _ = writeln!(out, "        db      {}", list.join(","));
        }
        let _ = writeln!(out, "FRAME_COUNT     equ     {}\nframe_src:", self.frames.len().max(1));
        if self.frames.is_empty() {
            out.push_str("        ds      64\n");
        }
        for (n, frame) in self.frames.iter().enumerate() {
            let _ = writeln!(out, "        ; frame {n}");
            for chunk in Self::frame_bytes(frame).chunks(16) {
                let list: Vec<String> = chunk.iter().map(|b| format!("${b:02X}")).collect();
                let _ = writeln!(out, "        db      {}", list.join(","));
            }
        }
        out.push_str(&self.effect_text());
        let _ = writeln!(out, "room_title:     db      \"{}\",0\n", self.room_title.replace('"', "'"));
        out
    }
}

/// A frame of any 16 rows of 16 characters, as the sheet holds it (see `Art::frame_bytes`).
pub fn rows_bytes<S: AsRef<str>>(rows: &[S]) -> Vec<u8> {
    let mut out = Vec::new();
    for row in rows {
        let mut picture = 0u16;
        let mut mask = 0u16;
        for (i, c) in row.as_ref().chars().take(16).enumerate() {
            let bit = 0x8000u16 >> i;
            if c == 'x' {
                picture |= bit;
            }
            if c == '.' {
                mask |= bit;
            }
        }
        out.extend([(picture >> 8) as u8, picture as u8, (mask >> 8) as u8, mask as u8]);
    }
    out
}

/// The same frame turned to face the other way.
pub fn mirrored(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|r| r.chars().rev().collect()).collect()
}

const BLANK: [&str; 8] = ["........"; 8];

/// The demo's art: tiles 0 empty, 1 brick, 2 platform, 3 ladder, 4 diamond, 5 spikes, 6 conveyor, 7 crumbling;
/// sprite frames 0 and 1 the player (standing, walking), 2 and 3 a bug.
pub fn demo_art() -> Art {
    let tiles = vec![
        (BLANK, 0x07),
        (["########", "#...#...", "#...#...", "########", "..#...#.", "..#...#.", "########", "........"], 0x42),
        (["########", "########", "..#..#..", "........", "........", "........", "........", "........"], 0x44),
        (["##....##", "##....##", "########", "##....##", "##....##", "########", "##....##", "##....##"], 0x05),
        (["...##...", "..####..", ".######.", "########", ".######.", "..####..", "...##...", "........"], 0x46),
        (["........", "........", "........", "........", "#...#...", "##..##..", "###.###.", "########"], 0x43),
        (["########", "#.#.#.#.", ".#.#.#.#", "########", "........", "........", "........", "........"], 0x47),
        (["##.####.", "#.#.#..#", "########", "#.##.##.", ".#..#.#.", "########", "........", "........"], 0x02),
    ];
    let mut map = vec![0u8; MAP_COLUMNS * MAP_ROWS];
    let mut put = |row: usize, col: usize, tile: u8| map[row * MAP_COLUMNS + col] = tile;
    for col in 0..MAP_COLUMNS {
        put(0, col, 1);
        put(19, col, 1);
    }
    for row in 0..MAP_ROWS {
        put(row, 0, 1);
        put(row, MAP_COLUMNS - 1, 1);
    }
    for (row, from, to) in [(15, 3, 11), (15, 20, 28), (11, 8, 14), (11, 21, 27), (7, 3, 9), (7, 16, 24)] {
        for col in from..=to {
            put(row, col, 2);
        }
    }
    for col in 12..=19 {
        put(15, col, 6);
    }
    for col in 15..=19 {
        put(11, col, 7);
    }
    for (col, from, to) in [(5, 7, 18), (24, 11, 18), (13, 11, 14)] {
        for row in from..=to {
            put(row, col, 3);
        }
    }
    for col in 14..=17 {
        put(18, col, 5);
    }
    for (row, col) in [(14, 6), (14, 9), (14, 23), (14, 26), (10, 10), (10, 24), (6, 5), (6, 8), (6, 18), (6, 22), (17, 3), (17, 28)] {
        put(row, col, 4);
    }
    let frames: Vec<Frame> = vec![PLAYER_STAND, PLAYER_WALK, BUG_A, BUG_B];
    let effects = vec![
        // 0: a blip, rising
        vec![Segment { frames: 6, period: 40, step: -4, kind: 0 }],
        // 1: a click
        vec![Segment { frames: 2, period: 30, step: 0, kind: 0 }],
        // 2: a diamond: two steps up
        vec![Segment { frames: 3, period: 60, step: -10, kind: 0 }, Segment { frames: 4, period: 28, step: -2, kind: 0 }],
        // 3: a crash of noise
        vec![Segment { frames: 8, period: 20, step: 3, kind: 1 }],
    ];
    Art { tiles, map, frames, effects, room_title: "PROVING GROUND".into() }
}

pub(crate) const PLAYER_STAND: Frame = [
    "......xxxx......",
    ".....xxxxxx.....",
    ".....xoxxox.....",
    ".....xxxxxx.....",
    "......xxxx......",
    ".......xx.......",
    "....xxxxxxxx....",
    "...xxxxxxxxxx...",
    "..xx.xxxxxx.xx..",
    "..xx.xxxxxx.xx..",
    "..xx.xxxxxx.xx..",
    ".....xxxxxx.....",
    ".....xx..xx.....",
    ".....xx..xx.....",
    ".....xx..xx.....",
    "....xxx..xxx....",
];

pub(crate) const PLAYER_WALK: Frame = [
    "......xxxx......",
    ".....xxxxxx.....",
    ".....xoxxox.....",
    ".....xxxxxx.....",
    "......xxxx......",
    ".......xx.......",
    ".....xxxxxx.....",
    "....xxxxxxxx....",
    "...xx.xxxx.xx...",
    "...xx.xxxx.xx...",
    "...xx.xxxx.xx...",
    ".....xxxxxx.....",
    "....xxx..xx.....",
    "...xxx....xx....",
    "..xxx.....xxx...",
    "..xx.......xxx..",
];

pub(crate) const BUG_A: Frame = [
    "................",
    "................",
    "....xx....xx....",
    ".....x....x.....",
    "....xxxxxxxx....",
    "...xxxxxxxxxx...",
    "..xxoxxxxxxoxx..",
    "..xxxxxxxxxxxx..",
    "..xxxxxxxxxxxx..",
    "..xxxxxxxxxxxx..",
    "...xxxxxxxxxx...",
    "....xxxxxxxx....",
    "...xx.xxxx.xx...",
    "..xx...xx...xx..",
    ".xx..........xx.",
    "................",
];

pub(crate) const BUG_B: Frame = [
    "................",
    "................",
    "....xx....xx....",
    ".....x....x.....",
    "....xxxxxxxx....",
    "...xxxxxxxxxx...",
    "..xxoxxxxxxoxx..",
    "..xxxxxxxxxxxx..",
    "..xxxxxxxxxxxx..",
    "..xxxxxxxxxxxx..",
    "...xxxxxxxxxx...",
    "....xxxxxxxx....",
    "....xx.xx.xx....",
    "...xx..xx..xx...",
    "..xx...xx...xx..",
    "................",
];

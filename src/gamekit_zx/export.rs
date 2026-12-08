//! The 48K export: a designer's game as generated source (the layer, the game's tables as DB lines, and the platformer
//! of `asm/game.asm`) that Limoniter's assembler turns into a tape. The source is the person's to keep and change; the
//! tables are DATA.md's, with the game's own below them (rooms, kinds, moves, actors).

use super::art::{Art, BUG_A, BUG_B, Frame, PLAYER_STAND, PLAYER_WALK, Segment, mirrored, rows_bytes};
use crate::gamekit::game::*;
use crate::gamekit::bytecode::{EV_EVERY, EV_VAR_AT_LEAST, EV_VAR_AT_MOST, Program, SCOPE_ACTOR, compile};
use crate::gamekit::rules::{Action, Rule};
use crate::i18n::{tf, tr};
use std::fmt::Write;
use std::path::Path;

/// What the 48K machine holds.
pub const MAX_KINDS_48K: usize = 32;
pub const MAX_ROOMS_48K: usize = 64;
/// The shifted sprites (768 bytes a frame, two frames a kind and the player's six) must end before the stack, at $FD00:
/// 7 kinds fill what is there.
pub const MAX_ACTOR_KINDS_48K: usize = 7;
pub const MAX_ACTORS_48K: usize = 9;
/// The player's frames: standing and walking to the right, to the left, then two climbing.
pub(crate) const PLAYER_FRAMES: usize = 6;

/// A generated game: its source, and what the release can't do yet.
pub struct Export {
    pub source: String,
    pub warnings: Vec<String>,
}

pub(crate) const PLAYER_CLIMB_A: Frame = [
    "....xxxx........",
    "...xxxxxx...xx..",
    "...xoxxox..xx...",
    "...xxxxxx.xx....",
    "....xxxx..x.....",
    ".....xx...x.....",
    "...xxxxxxxx.....",
    "..xx.xxxxxx.....",
    "..xx.xxxxxx.....",
    ".....xxxxxx.....",
    ".....xxxxxx.....",
    "....xxx.xxx.....",
    "....xx...xx.....",
    "...xxx...xx.....",
    "...xx....xxx....",
    "..xxx....xx.....",
];

pub(crate) const PLAYER_CLIMB_B: Frame = [
    "........xxxx....",
    "..xx...xxxxxx...",
    "...xx..xoxxox...",
    "....xx.xxxxxx...",
    ".....x..xxxx....",
    ".....x...xx.....",
    ".....xxxxxxxx...",
    ".....xxxxxx.xx..",
    ".....xxxxxx.xx..",
    ".....xxxxxx.....",
    ".....xxxxxx.....",
    ".....xxx.xxx....",
    ".....xx...xx....",
    ".....xx...xxx...",
    "....xxx....xx...",
    ".....xx....xxx..",
];

pub(crate) const SPIKE_A: Frame = [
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

/// A lift's plain look: a slab, in the bottom rows of its 16 by 16 picture (its box is the slab).
pub(crate) const LIFT_A: Frame = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "xxxxxxxxxxxxxxxx",
    "x.x.x.x.x.x.x.x.",
    "xxxxxxxxxxxxxxxx",
    ".x............x.",
];

/// The Spectrum's ink for a colour (blue 1, red 2, green 4) and BRIGHT for a light one.
pub(crate) fn ink(colour: [u8; 3]) -> u8 {
    let [r, g, b] = colour;
    let ink = u8::from(b > 127) | (u8::from(r > 127) << 1) | (u8::from(g > 127) << 2);
    let bright = if r.max(g).max(b) > 200 { 64 } else { 0 };
    if ink == 0 { 7 } else { ink | bright }
}

pub(crate) fn db_lines(out: &mut String, bytes: &[u8], per_line: usize) {
    for chunk in bytes.chunks(per_line) {
        let list: Vec<String> = chunk.iter().map(|b| format!("${b:02X}")).collect();
        let _ = writeln!(out, "        db      {}", list.join(","));
    }
}

pub(crate) fn dec_lines(out: &mut String, bytes: &[u8], per_line: usize) {
    for chunk in bytes.chunks(per_line) {
        let list: Vec<String> = chunk.iter().map(|b| b.to_string()).collect();
        let _ = writeln!(out, "        db      {}", list.join(","));
    }
}

/// A text for the ROM's characters (32 to 127), as a DB line's quoted string.
pub(crate) fn plain_text(text: &str, width: usize) -> String {
    let mut s: String = text.chars().map(|c| if (' '..='~').contains(&c) && c != '"' { c } else if c == '"' { '\'' } else { '?' }).take(width).collect();
    while s.chars().count() < width {
        s.push(' ');
    }
    s
}

/// The picture (eight bytes) and attribute of each tile kind: from the release's tile map, or the plain look made
/// from the kinds' colours.
fn tiles_of(game: &Game, release: Option<&Release>, folder: Option<&Path>, warnings: &mut Vec<String>) -> (Vec<u8>, Vec<u8>) {
    let plain = crate::gamekit::sample::starter_tile_map(game);
    let mut project = plain.clone();
    if let (Some(file), Some(folder)) = (release.and_then(|r| r.tiles.as_ref()).filter(|f| !f.is_empty()), folder) {
        match std::fs::read_to_string(folder.join(file)).map_err(|e| e.to_string()).and_then(|t| crate::tile_map::Project::from_text(&t)) {
            Ok(p) if p.mode == crate::tile_map::Mode::Spectrum => project = p,
            Ok(_) => warnings.push(tf!("The tile map {file} isn't a ZX Spectrum one: the plain look is used.")),
            Err(e) => warnings.push(tf!("The tile map {file} can't be read ({e}): the plain look is used.")),
        }
    } else if release.is_some_and(|r| r.tiles.as_ref().is_some_and(|f| !f.is_empty())) {
        warnings.push(tr("The game isn't saved yet, so its tile map can't be found: the plain look is used.").to_string());
    }
    let mut gfx = vec![0u8; MAX_KINDS_48K * 8];
    let mut attrs = vec![7u8; MAX_KINDS_48K];
    for k in 0..game.kinds.len().min(MAX_KINDS_48K) {
        // A kind the tile map has no picture for takes the plain look's.
        let source = if k < project.tiles.len() { &project } else { &plain };
        let ch = source.tile_char(k, 0);
        if let Some(c) = source.chars.get(ch) {
            for y in 0..8 {
                gfx[k * 8 + y] = (0..8).fold(0u8, |b, x| if c.pixels[y * 8 + x] != 0 { b | 0x80 >> x } else { b });
            }
            attrs[k] = source.colours_for(k, ch)[0];
        }
    }
    (gfx, attrs)
}

/// The frames of a picture file: 16 by 16 pieces side by side, as rows of `x` (drawn), ` ` (opaque, blank) and `.`
/// (see-through, from the picture's clear places), which become the picture and the mask.
pub(crate) fn picture_frames(folder: &Path, file: &str) -> Result<Vec<Vec<String>>, String> {
    let bytes = std::fs::read(folder.join(file)).map_err(|e| e.to_string())?;
    let page = crate::paint::files::load(file, bytes)?;
    if page.height != 16 || page.width < 16 || page.width % 16 != 0 {
        return Err(tf!("a sprite picture is 16 high and a whole number of 16 wide frames across (this is {} by {})", page.width, page.height));
    }
    let solid = crate::paint::seethrough::solid(&page);
    let flat = crate::paint::flatten::flatten(&page);
    Ok((0..page.width / 16)
        .map(|f| {
            (0..16)
                .map(|y| {
                    (0..16)
                        .map(|x| {
                            let at = y * page.width + f * 16 + x;
                            if !solid[at] {
                                '.'
                            } else if flat.rgb[at].iter().map(|c| u32::from(*c)).sum::<u32>() >= 96 {
                                'x'
                            } else {
                                ' '
                            }
                        })
                        .collect()
                })
                .collect()
        })
        .collect())
}

pub(crate) fn mirror_rows(rows: &[String]) -> Vec<String> {
    rows.iter().map(|r| r.chars().rev().collect()).collect()
}

/// The sprite frames: the player's six, then two for each kind of actor, as 64 bytes each: from the release's
/// pictures where it has them, else the plain look.
fn frames_of(game: &Game, release: Option<&Release>, folder: Option<&Path>, warnings: &mut Vec<String>) -> Vec<Vec<u8>> {
    let mut pictures: Vec<Option<Vec<Vec<String>>>> = Vec::new();
    for n in 0..=game.actor_kinds.len() {
        let file = release.and_then(|r| r.sprites.get(n)).filter(|f| !f.is_empty());
        pictures.push(match (file, folder) {
            (Some(file), Some(folder)) => match picture_frames(folder, file) {
                Ok(f) if !f.is_empty() => Some(f),
                Ok(_) => None,
                Err(e) => {
                    warnings.push(tf!("The sprite picture {file} can't be used ({e}): the plain look is used."));
                    None
                }
            },
            (Some(_), None) => {
                if n == 0 {
                    warnings.push(tr("The game isn't saved yet, so its sprite pictures can't be found: the plain look is used.").to_string());
                }
                None
            }
            _ => None,
        });
    }
    let mut frames = Vec::new();
    match pictures[0].take() {
        Some(f) => {
            let get = |i: usize| f[i.min(f.len() - 1)].clone();
            if f.len() >= 6 {
                frames.extend((0..6).map(|i| rows_bytes(&f[i])));
            } else {
                let (stand, walk) = (get(0), get(1));
                frames.extend([rows_bytes(&stand), rows_bytes(&walk), rows_bytes(&mirror_rows(&stand)), rows_bytes(&mirror_rows(&walk)), rows_bytes(&get(2)), rows_bytes(&mirror_rows(&get(2)))]);
            }
        }
        None => frames.extend([rows_bytes(&PLAYER_STAND), rows_bytes(&PLAYER_WALK), rows_bytes(&mirrored(&PLAYER_STAND)), rows_bytes(&mirrored(&PLAYER_WALK)), rows_bytes(&PLAYER_CLIMB_A), rows_bytes(&PLAYER_CLIMB_B)]),
    }
    for (n, k) in game.actor_kinds.iter().enumerate() {
        match pictures[n + 1].take() {
            Some(f) => {
                frames.push(rows_bytes(&f[0]));
                frames.push(rows_bytes(&f[1.min(f.len() - 1)]));
            }
            None if k.lift => {
                frames.push(rows_bytes(&LIFT_A));
                frames.push(rows_bytes(&LIFT_A));
            }
            None if !k.moves() => {
                frames.push(rows_bytes(&SPIKE_A));
                frames.push(rows_bytes(&SPIKE_A));
            }
            None => {
                frames.push(rows_bytes(&BUG_A));
                frames.push(rows_bytes(&BUG_B));
            }
        }
    }
    frames
}

/// The cells of a room as (count, kind) pairs.
fn runs(cells: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let kind = cells[i];
        let mut n = 1;
        while i + n < cells.len() && cells[i + n] == kind && n < 255 {
            n += 1;
        }
        out.push(n as u8);
        out.push(kind);
        i += n;
    }
    out
}

fn byte_in(value: i32, what: impl Fn() -> String) -> Result<u8, String> {
    u8::try_from(value).map_err(|_| what())
}

/// Which effect (0 collect, 1 the exit opens, 2 an extra life, 3 a death, 4 a jump) a sound's name plays: the
/// ready-made names their own, any other by its letters, so the same name always sounds the same.
pub(crate) fn effect_for(name: &str) -> u8 {
    match name.to_lowercase().as_str() {
        "collect" => 0,
        "exit opens" => 1,
        "extra life" => 2,
        "die" | "death" | "died" | "lose life" => 3,
        "jump" => 4,
        other => (other.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) % 5) as u8,
    }
}

/// Every rule of the game, wherever it is kept.
pub(crate) fn all_rules(game: &Game) -> impl Iterator<Item = &Rule> {
    game.rules.iter().chain(game.rooms.iter().flat_map(|r| &r.rules)).chain(game.kinds.iter().flat_map(|k| &k.rules)).chain(game.actor_kinds.iter().flat_map(|k| &k.rules))
}

/// What the 48K release can't do exactly as the reference does, found in the game's rules.
pub(crate) fn rule_warnings(game: &Game, warnings: &mut Vec<String>, machine: &str) {
    let (mut big_ability, mut far, mut actors) = (false, false, false);
    for r in all_rules(game) {
        for a in &r.actions {
            match a {
                Action::SetAbility { value, .. } | Action::AbilityFor { value, .. } => big_ability |= *value > 255,
                Action::AddActor { x, y, .. } => {
                    actors = true;
                    far |= !(0..=255).contains(x) || !(0..=255).contains(y);
                }
                Action::Teleport { x, y, .. } => far |= !(0..=248).contains(x) || !(0..=144).contains(y),
                _ => {}
            }
        }
    }
    if game.states.iter().any(|s| s.abilities.iter().any(|(_, v)| *v > 255)) {
        big_ability = true;
    }
    if big_ability {
        warnings.push(tf!("The {machine} release holds an ability's value as one byte: values above 255 are held as 255."));
    }
    if far {
        warnings.push(tf!("The {machine} release holds a position as one byte: an actor or a teleport outside 0 to 255 is placed wrongly."));
    }
    if actors {
        warnings.push(tf!("The {machine} release holds {MAX_ACTORS_48K} actors in a room: an actor added to a room that has that many is not added."));
    }
    if (3..game.counters.len()).filter(|i| game.counters[*i].show).count() > 2 {
        warnings.push(tf!("The {machine} release's status bar shows two counters beyond score, lives and air: the rest are kept but not shown."));
    }
}

/// The compiled rules as the Z80's tables (see `dispatch` in game.asm): the rule table in rows, the code, the
/// `every` periods, which events have a rule, the player states, the texts and the sounds' effects.
pub(crate) fn program_tables(program: &Program, game: &Game) -> String {
    let mut out = String::from("\n; ---- the rules, compiled (GAMEKIT-BYTECODE.md) ----\n\n");
    // An actor kind's `every` rule is run by the actor's own step (class 15), not by the tick's event (class 3).
    let class = |r: &crate::gamekit::bytecode::RuleEntry| if r.event == EV_VAR_AT_LEAST || r.event == EV_VAR_AT_MOST { 14 } else if r.event == EV_EVERY && r.scope == SCOPE_ACTOR { 15 } else { r.event };
    let _ = writeln!(out, "rules_n:        db      {}", program.rules.len());
    out.push_str("rule_class:                             ; the class of each rule's event: 4 and 5 are 14, the variable's change; an actor kind's `every` is 15\n");
    let classes: Vec<u8> = program.rules.iter().map(class).collect();
    db_lines(&mut out, &classes, 16);
    out.push_str("rules:                                  ; scope, scope number, event, byte argument (an `every` rule's place in every_period, 255 for none), word argument, code\n");
    let mut periods: Vec<u16> = Vec::new();
    for r in &program.rules {
        let mut arg_a = r.arg_a;
        if r.event == EV_EVERY {
            if r.arg_b == 0 {
                arg_a = 255;
            } else {
                arg_a = periods.len() as u8;
                periods.push(r.arg_b);
            }
        }
        let b = r.arg_b.to_le_bytes();
        let c = r.code.to_le_bytes();
        let _ = writeln!(out, "        db      {},{},{},{},{},{},{},{}", r.scope, r.scope_id, r.event, arg_a, b[0], b[1], c[0], c[1]);
    }
    out.push_str("rule_code:\n");
    db_lines(&mut out, &program.code, 16);
    let _ = writeln!(out, "every_n:        db      {}", periods.len());
    out.push_str("every_period:\n");
    if periods.is_empty() {
        out.push_str("        dw      0\n");
    }
    for p in &periods {
        let _ = writeln!(out, "        dw      {p}");
    }
    // The actor kinds' own `every` rules, as lists of rule numbers: atick_off[k] to atick_off[k + 1] is kind k's slice.
    let mut list: Vec<u8> = Vec::new();
    let mut offsets: Vec<u8> = Vec::new();
    for k in 0..game.actor_kinds.len() {
        offsets.push(list.len() as u8);
        for (n, r) in program.rules.iter().enumerate() {
            if r.scope == SCOPE_ACTOR && usize::from(r.scope_id) == k && r.event == EV_EVERY && r.arg_b > 0 {
                list.push(n as u8);
            }
        }
    }
    offsets.push(list.len() as u8);
    out.push_str("atick_off:                              ; for each actor kind, where its `every` rules start in atick_list; one more at the end\n");
    db_lines(&mut out, &offsets, 16);
    out.push_str("atick_list:                             ; the rules' numbers, kind by kind, in the table's order\n");
    if list.is_empty() {
        out.push_str("        db      0\n");
    } else {
        db_lines(&mut out, &list, 16);
    }
    let _ = writeln!(out, "has_lifts:      db      {}", u8::from(game.actor_kinds.iter().any(|k| k.lift)));
    let mut present = [0u8; 16];
    for c in &classes {
        present[usize::from(*c)] = 1;
    }
    out.push_str("ev_present:                             ; 1 for each event that some rule answers\n");
    db_lines(&mut out, &present, 16);
    let _ = writeln!(out, "state_n:        db      {}", program.states.len());
    out.push_str("state_ptrs:\n");
    if program.states.is_empty() {
        out.push_str("        dw      0\n");
    }
    for n in 0..program.states.len() {
        let _ = writeln!(out, "        dw      state_{n}");
    }
    for (n, st) in program.states.iter().enumerate() {
        let list: Vec<String> = st.iter().flat_map(|(a, v)| [a.to_string(), (*v).min(255).to_string()]).collect();
        let _ = writeln!(out, "state_{n}:       db      {}{}{}", st.len(), if list.is_empty() { "" } else { "," }, list.join(","));
    }
    // The texts: a message is shown on the status bar's name row (32 letters); a sound is one of the five effects.
    out.push_str("msg_ptrs:\n");
    if program.strings.is_empty() {
        out.push_str("        dw      0\n");
    }
    for n in 0..program.strings.len() {
        let _ = writeln!(out, "        dw      msg_{n}");
    }
    for (n, t) in program.strings.iter().enumerate() {
        let _ = writeln!(out, "msg_{n}:         db      \"{}\",0", plain_text(t, 32));
    }
    let sounds: Vec<String> = program.strings.iter().map(|t| effect_for(t).to_string()).collect();
    let _ = writeln!(out, "snd_map:        db      {}", if sounds.is_empty() { "255".to_string() } else { sounds.join(",") });
    // The counters shown on the status bar beyond score, lives and air: two at most.
    let shown: Vec<usize> = (3..game.counters.len()).filter(|i| game.counters[*i].show).take(2).collect();
    let _ = writeln!(out, "xs_n:           db      {}", shown.len());
    out.push_str("xs_table:                               ; the counter, its column, its name (6 letters and a space), 0\n");
    for (k, i) in shown.iter().enumerate() {
        let _ = writeln!(out, "        db      {},{},\"{}\",0", i, k * 16, plain_text(&game.counters[*i].name.to_uppercase(), 6) + " ");
    }
    if shown.is_empty() {
        out.push_str("        db      0\n");
    }
    let _ = writeln!(out, "kind_count:     db      {}", game.kinds.len());
    out
}

/// What a machine's release holds, for the limits every release checks.
pub(crate) struct Limits {
    pub machine: &'static str,
    pub kinds: usize,
    pub rooms: usize,
    pub actor_kinds: usize,
}

/// The game is within what the machine holds.
pub(crate) fn check_limits(game: &Game, limits: &Limits) -> Result<(), String> {
    let (machine, max) = (limits.machine, limits);
    if game.kinds.len() > max.kinds {
        return Err(tf!("The {machine} release holds {} tile kinds, this game has {}.", max.kinds, game.kinds.len()));
    }
    if game.rooms.len() > max.rooms {
        return Err(tf!("The {machine} release holds {} rooms, this game has {}.", max.rooms, game.rooms.len()));
    }
    if game.actor_kinds.len() > max.actor_kinds {
        return Err(tf!("The {machine} release holds {} actor kinds, this game has {}.", max.actor_kinds, game.actor_kinds.len()));
    }
    if game.moves.jump.len() > 255 {
        return Err(tf!("The jump table is too long for the {machine} release (255 at most)."));
    }
    Ok(())
}

/// The game's own tables, which every release's Z80 reads as they are: the kinds' flags, the moves, the counters, the
/// actor kinds, the rooms and their actors, the compiled rules and the texts.
pub(crate) fn game_tables(game: &Game, program: &Program, machine: &str) -> Result<String, String> {
    // Tile kinds: flags, what touching does, the conveyor, the crumbling.
    let (mut flags, mut fx, mut conv, mut crumble) = (vec![0u8; 32], vec![0u8; 32], vec![0u8; 32], vec![0u8; 32]);
    for (k, kind) in game.kinds.iter().enumerate().take(32) {
        let mut f = 0u8;
        if kind.block == Block::Solid {
            f |= 1;
        }
        if kind.block != Block::None {
            f |= 2;
        }
        if kind.climb {
            f |= 4;
        }
        if kind.slippery {
            f |= 8;
        }
        if kind.pickup {
            f |= 16;
        }
        if kind.door {
            f |= 32;
        }
        flags[k] = f;
        fx[k] = u8::from(program.tile_listens(k as u8));
        conv[k] = kind.conveyor as u8;
        crumble[k] = kind.crumble;
    }
    // Actor kinds.
    let mut kinds = String::new();
    for (n, k) in game.actor_kinds.iter().enumerate() {
        let _ = writeln!(kinds, "        db      {},0,0,{},{},0,{},${:02X}      ; {}", u8::from(k.lift), k.w, k.h, PLAYER_FRAMES + 2 * n, ink(k.colour), plain_text(&k.name, 20).trim_end());
    }
    // Rooms.
    let mut rooms = String::from("room_table:\n");
    for n in 0..game.rooms.len() {
        let _ = writeln!(rooms, "        dw      room_{n}");
    }
    for (n, room) in game.rooms.iter().enumerate() {
        let r = n + 1;
        if room.actors.len() > MAX_ACTORS_48K {
            return Err(tf!("Room {r} has {} actors: the {machine} release holds {MAX_ACTORS_48K} in a room.", room.actors.len()));
        }
        let start_x = byte_in(i32::from(room.start.0), || tf!("The player's start in room {r} is outside the room."))?;
        let start_y = byte_in(i32::from(room.start.1), || tf!("The player's start in room {r} is outside the room."))?;
        if start_x > 248 || start_y > 144 {
            return Err(tf!("The player's start in room {r} is outside the room."));
        }
        let edge = |e: Option<u16>| e.map_or(255, |v| v as u8);
        let _ = writeln!(rooms, "room_{n}:                               ; {}", plain_text(&room.name, 24).trim_end());
        let _ = writeln!(rooms, "        db      {start_x},{start_y},{},{},{},{},{},{}", edge(room.exits[0]), edge(room.exits[1]), edge(room.exits[2]), edge(room.exits[3]), edge(room.next), room.actors.len());
        let _ = writeln!(rooms, "        dw      room_cells_{n},room_name_{n}");
        for a in &room.actors {
            let bad = || tf!("An actor in room {r} is outside the {machine} release's 0 to 255.");
            let (x, y, x2, y2) = (byte_in(i32::from(a.x), bad)?, byte_in(i32::from(a.y), bad)?, byte_in(i32::from(a.x2), bad)?, byte_in(i32::from(a.y2), bad)?);
            let _ = writeln!(rooms, "        db      {},{x},{y},{x2},{y2}", a.kind);
        }
    }
    for (n, room) in game.rooms.iter().enumerate() {
        let _ = writeln!(rooms, "room_name_{n}:   db      \"{}\",0", plain_text(&room.name, 32));
        let _ = writeln!(rooms, "room_cells_{n}:");
        dec_lines(&mut rooms, &runs(&room.cells), 16);
    }
    let mut tables = String::new();
    let m = &game.moves;
    let _ = writeln!(tables, "\n; ---- the game: kinds, moves, rooms, actors ----\n");
    let _ = writeln!(tables, "kt_flags_src:");
    db_lines(&mut tables, &flags, 16);
    let _ = writeln!(tables, "kt_fx_src:                              ; 1 for a kind whose touching has a rule");
    db_lines(&mut tables, &fx, 16);
    let _ = writeln!(tables, "kt_conv_src:");
    db_lines(&mut tables, &conv, 16);
    let _ = writeln!(tables, "kt_crum_src:");
    db_lines(&mut tables, &crumble, 16);
    let _ = writeln!(tables, "moves:          db      {},{},{},{},{},{},{},{}      ; walk, climb, climb speed, fall speed, max fall, steer, jump table length, fall measured from a jump's top", m.walk_speed, u8::from(m.climb), m.climb_speed, m.fall_speed, m.max_fall.min(255), u8::from(m.steer), m.jump.len(), u8::from(m.fall_from_top));
    let _ = writeln!(tables, "jump_table:");
    dec_lines(&mut tables, &m.jump.iter().map(|v| *v as u8).collect::<Vec<u8>>(), 16);
    let counter = |i: usize| game.counters.get(i).map_or((0u16, 65535u16), |c| (c.initial.clamp(0, 65535).min(c.max.max(0)) as u16, c.max.clamp(0, 65535) as u16));
    let initial: Vec<String> = (0..16).map(|i| counter(i).0.to_string()).collect();
    let maxes: Vec<String> = (0..16).map(|i| counter(i).1.to_string()).collect();
    let _ = writeln!(tables, "var_init:       dw      {}      ; the counters at the start", initial.join(","));
    let _ = writeln!(tables, "var_max:        dw      {}", maxes.join(","));
    let _ = writeln!(tables, "game_seed:      dw      {}", game.seed);
    let _ = writeln!(tables, "actor_kinds:                            ; lift (1: carries the player), 0, 0, w, h, 0, frame, colour");
    tables.push_str(&kinds);
    if game.actor_kinds.is_empty() {
        tables.push_str("        ds      8\n");
    }
    tables.push_str(&rooms);
    tables.push_str(&program_tables(program, game));
    let _ = writeln!(tables, "txt_over:       db      \"{}\",0", plain_text(tr("GAME OVER - FIRE TO PLAY AGAIN"), 32));
    let _ = writeln!(tables, "txt_won:        db      \"{}\",0", plain_text(tr("WELL DONE - FIRE TO PLAY AGAIN"), 32));
    Ok(tables)
}

/// The generated source of a game for the 48K Spectrum. `folder` is where the game's file is (its release's pictures
/// are beside it).
pub fn export(game: &Game, folder: Option<&Path>) -> Result<Export, String> {
    game.check()?;
    let mut warnings = Vec::new();
    check_limits(game, &Limits { machine: "48K", kinds: MAX_KINDS_48K, rooms: MAX_ROOMS_48K, actor_kinds: MAX_ACTOR_KINDS_48K })?;
    let program = compile(game).map_err(|errors| errors.join("; "))?;
    rule_warnings(game, &mut warnings, "48K");
    let release = game.release("ZX Spectrum 48K");
    if release.is_some_and(|r| !r.sounds.is_empty()) {
        warnings.push(tr("The release's sound effect files aren't used yet: the release has its own effects.").to_string());
    }
    let music = super::music::music_for(game, release, folder, &program, crate::chiptrack::z80::Target::Spectrum128, &mut warnings)?;
    let game_part = game_tables(game, &program, "48K")?;
    // The tile tables, first: the layer needs them at $8000.
    let (gfx, attrs) = tiles_of(game, release, folder, &mut warnings);
    let mut tables = String::from("\n; ---- the data tables (DATA.md) ----\n\ntile_gfx:\n");
    for (n, chunk) in gfx.chunks(8).enumerate() {
        let _ = write!(tables, "        db      ");
        let list: Vec<String> = chunk.iter().map(|b| format!("${b:02X}")).collect();
        let _ = writeln!(tables, "{}                      ; tile kind {n}", list.join(","));
    }
    tables.push_str("tile_attr:\n");
    db_lines(&mut tables, &attrs, 8);
    let frames = frames_of(game, release, folder, &mut warnings);
    let _ = writeln!(tables, "FRAME_COUNT     equ     {}\nframe_src:", frames.len());
    for (n, f) in frames.iter().enumerate() {
        let _ = writeln!(tables, "        ; frame {n}");
        db_lines(&mut tables, f, 16);
    }
    // 0 collect, 1 the exit opens, 2 an extra life, 3 a death, 4 a jump.
    let seg = |frames: u8, period: u8, step: i8, kind: u8| Segment { frames, period, step, kind };
    let effects = Art { tiles: vec![], map: vec![], frames: vec![], effects: vec![vec![seg(3, 60, -10, 0), seg(4, 28, -2, 0)], vec![seg(4, 50, -6, 0), seg(6, 30, -3, 0)], vec![seg(3, 60, -8, 0), seg(3, 40, -6, 0), seg(5, 24, -2, 0)], vec![seg(10, 20, 3, 1)], vec![seg(4, 40, -4, 0)]], room_title: String::new() };
    tables.push_str(&effects.effect_text());
    tables.push_str(&game_part);
    if let Some(m) = &music {
        tables.push_str(&m.tables);
    }
    let header = tf!(
        "; {}: the 48K ZX Spectrum release of a Limoniter game, made by the game kit's export.\n; This file is yours: the layer (drawing, sprites, keys, sound), the game's data and the platformer's code are all here,\n; and Limoniter's assembler builds it (F9 runs it). Change the game in the designer and export again to remake it.\n\n",
        game.name
    );
    let defines = format!("{header}GAME_VARS_SIZE  equ     1700\nGK_AKINDS       equ     {}\nGK_ROOMS        equ     {}\n{}", game.actor_kinds.len(), game.rooms.len(), music.as_ref().map_or("", |m| m.defines.as_str()));
    Ok(Export { source: super::game_source(&defines, &tables), warnings })
}

/// The loading screen of a release: its title picture if it is a raw screen (a `.scr`), else made from the name.
pub fn screen_of(game: &Game, folder: Option<&Path>, warnings: &mut Vec<String>) -> Vec<u8> {
    if let Some(file) = game.release("ZX Spectrum 48K").and_then(|r| r.title.as_ref()).filter(|f| !f.is_empty()) {
        match folder.map(|f| std::fs::read(f.join(file))) {
            Some(Ok(bytes)) if bytes.len() == 6912 => return bytes,
            _ => warnings.push(tf!("The title picture {file} isn't a 6912-byte screen (.scr) that can be read: a loading screen is made instead.")),
        }
    }
    let title: String = game.name.to_uppercase().chars().filter(|c| (' '..='~').contains(c)).take(16).collect();
    super::loading_screen(&title, &tr("MADE WITH LIMONITER").to_uppercase())
}

/// The game's tape: the source assembled, with its loader and loading screen. The report says what it is and what
/// isn't used yet.
pub fn build_tap(game: &Game, folder: Option<&Path>) -> Result<(Vec<u8>, Export), String> {
    let mut export = export(game, folder)?;
    let assembled = crate::assemblers::assemble_own(crate::assemblers::Cpu::Z80, Path::new("game.asm"), &export.source).assembly;
    if !assembled.ok() {
        let first = assembled.problems.first().map(|p| tf!("line {}: {}", p.line + 1, p.message)).unwrap_or_default();
        return Err(tf!("The generated source doesn't assemble ({first})."));
    }
    let shifted_end = assembled.symbols.get("shifted_end").copied().unwrap_or(0);
    if shifted_end >= 0xFB00 {
        return Err(tf!("The game doesn't fit in the 48K Spectrum: it needs memory to ${shifted_end:04X}, and $FB00 is the limit. Use fewer or smaller rooms or actor kinds."));
    }
    let screen = screen_of(game, folder, &mut export.warnings);
    let name: String = game.name.chars().filter(|c| (' '..='~').contains(c)).take(10).collect();
    let tap = super::release_tap(&assembled, if name.is_empty() { "game" } else { &name }, &screen)?;
    Ok((tap, export))
}

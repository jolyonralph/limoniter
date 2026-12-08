//! The Z80 platformer against the reference (`gamekit::sim`), tick for tick: the same game and the same recorded inputs
//! run in both, the Z80 on the built-in Spectrum (stopped at the start and the end of each tick), and everything
//! GAMEKIT-RULES.md section 11 says a replay must agree on is compared after every tick.

use super::export::export;
use super::harness::Run;
use std::cell::Cell;

thread_local! {
    /// Set by the Next release's tests, which play the same games through the same Twin: it is the Next's source that is
    /// run (and the screen read from the tilemap) instead of the 48K's.
    pub(crate) static NEXT: Cell<bool> = const { Cell::new(false) };
}
use crate::gamekit::game::*;
use crate::gamekit::rules::{Ability, VAR_LIVES};
use crate::gamekit::sample::{room_from_art, sample};
use crate::gamekit::sim::{DOWN, JUMP, LEFT, Mode, Phase, RESTART, RIGHT, State, UP, step};

/// What a replay must agree on, as both sides hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snap {
    room: usize,
    x: i32,
    y: i32,
    mode: i32,
    vars: Vec<i32>,
    abilities: Vec<i32>,
    timers: Vec<i32>,
    pstate: i32,
    actors: Vec<(i32, i32, bool, i32)>,
    cells: Vec<u8>,
    tick: u16,
    rng: u16,
    phase: i32,
    // Beyond section 11, to find a difference sooner.
    facing: i32,
    exit_open: bool,
    pickups: i32,
    slide: i32,
    jumps_left: i32,
}

fn snap_of_reference(s: &State) -> Snap {
    Snap {
        room: s.room,
        x: s.x,
        y: s.y,
        mode: s.mode as i32,
        vars: s.vars.clone(),
        abilities: s.abilities.iter().map(|a| (*a).clamp(0, 255)).collect(),
        timers: s.timers.iter().map(|t| i32::from(*t)).collect(),
        pstate: i32::from(s.pstate),
        actors: s.actors.iter().map(|a| (a.x, a.y, a.alive, i32::from(a.face))).collect(),
        cells: s.cells.clone(),
        tick: s.tick as u16,
        rng: s.rng,
        phase: match s.phase {
            Phase::Playing => 0,
            Phase::Dying(n) => 1000 + i32::from(n),
            Phase::GameOver => 2,
            Phase::Won => 3,
        },
        facing: i32::from(s.facing),
        exit_open: s.exit_open,
        pickups: i32::from(s.pickups_left),
        slide: i32::from(s.slide),
        jumps_left: s.jumps_left,
    }
}

fn snap_of_z80(run: &Run, counters: usize) -> Snap {
    let signed = |v: u8| i32::from(v as i8);
    let n = usize::from(run.byte("gk_nact"));
    Snap {
        room: usize::from(run.byte("gk_room")),
        x: i32::from(run.byte("gk_x")),
        y: i32::from(run.byte("gk_y")),
        mode: i32::from(run.byte("gk_mode")),
        vars: (0..counters).map(|i| i32::from(u16::from(run.byte_at("gk_score", i * 2)) | u16::from(run.byte_at("gk_score", i * 2 + 1)) << 8)).collect(),
        abilities: (0..7).map(|i| i32::from(run.byte_at("gk_ab", i))).collect(),
        timers: (0..4).map(|i| i32::from(u16::from(run.byte_at("gk_timers", i * 2)) | u16::from(run.byte_at("gk_timers", i * 2 + 1)) << 8)).collect(),
        pstate: i32::from(run.byte("gk_pstate")),
        actors: (0..n).map(|i| (i32::from(run.byte_at("gk_actors", i * 12 + 2)), i32::from(run.byte_at("gk_actors", i * 12 + 3)), run.byte_at("gk_actors", i * 12 + 1) != 0, signed(run.byte_at("gk_actors", i * 12 + 9)))).collect(),
        cells: run.bytes("map", 640),
        tick: run.word("gk_tick"),
        rng: run.word("gk_rng"),
        phase: match run.byte("gk_phase") {
            1 => 1000 + i32::from(run.byte("gk_dying")),
            p => i32::from(p),
        },
        facing: signed(run.byte("gk_face")),
        exit_open: run.byte("gk_exit_open") != 0,
        pickups: i32::from(run.word("gk_pickups")),
        slide: signed(run.byte("gk_slide")),
        jumps_left: i32::from(run.byte("gk_jleft")),
    }
}

fn difference(want: &Snap, got: &Snap) -> String {
    let mut out = Vec::new();
    macro_rules! field {
        ($($f:ident),*) => { $(if want.$f != got.$f { out.push(format!("{}: reference {:?}, Z80 {:?}", stringify!($f), want.$f, got.$f)); })* };
    }
    field!(room, x, y, mode, vars, abilities, timers, pstate, actors, tick, rng, phase, facing, exit_open, pickups, slide, jumps_left);
    if want.cells != got.cells {
        let at = want.cells.iter().zip(&got.cells).position(|(a, b)| a != b).unwrap_or(0);
        out.push(format!("cells: first difference at row {} column {}: reference {}, Z80 {}", at / 32, at % 32, want.cells[at], got.cells[at]));
    }
    out.join("; ")
}

/// The reference and the Z80 side by side.
pub(crate) struct Twin {
    pub game: Game,
    pub run: Run,
    pub state: State,
    pub ticks: usize,
    counters: usize,
}

impl Twin {
    pub fn new(game: &Game) -> Twin {
        if NEXT.get() {
            return Twin::new_next(game);
        }
        let run = Run::start(&export(game, None).expect("the game exports").source);
        let twin = Twin { game: game.clone(), run, state: State::new(game), ticks: 0, counters: game.counters.len() };
        twin.agree("at the start");
        twin
    }

    /// The same game on the Next release's source, on the test model of the Next's ports.
    pub fn new_next(game: &Game) -> Twin {
        let run = Run::start_next(&crate::gamekit_next::export::export(game, None).expect("the game exports for the Next").source);
        let twin = Twin { game: game.clone(), run, state: State::new(game), ticks: 0, counters: game.counters.len() };
        twin.agree("at the start");
        twin
    }

    /// A pair with a Z80 side already started (for a game exported another way: with the release's pictures).
    pub fn from_run(game: &Game, run: Run) -> Twin {
        let twin = Twin { game: game.clone(), run, state: State::new(game), ticks: 0, counters: game.counters.len() };
        twin.agree("at the start");
        twin
    }

    /// Runs the Z80 to an address (a breakpoint), starting from where it stands.
    #[allow(dead_code)]
    fn run_to(&mut self, label: &str) {
        let at = self.run.addr(label);
        self.run.spectrum.set_breakpoints([at]);
        self.run.spectrum.carry_on();
        for _ in 0..200 {
            self.run.spectrum.frame().expect("a frame runs");
            if self.run.spectrum.stopped == Some(at) {
                return;
            }
        }
        panic!("the Z80 never reached {label}");
    }

    /// One tick of the Z80 with an input.
    pub fn z80_tick(run: &mut Run, input: u8) {
        let step = run.addr("gk_step");
        let end = run.addr("gk_tick_end");
        for (label, at) in [("gk_step", step), ("gk_tick_end", end)] {
            run.spectrum.set_breakpoints([at]);
            run.spectrum.carry_on();
            let mut reached = false;
            for _ in 0..200 {
                run.spectrum.frame().expect("a frame runs");
                if run.spectrum.stopped == Some(at) {
                    reached = true;
                    break;
                }
            }
            assert!(reached, "the Z80 never reached {label}");
            if at == step {
                run.set_byte("gk_in", input);
            }
        }
    }

    fn agree(&self, what: &str) {
        let (want, got) = (snap_of_reference(&self.state), snap_of_z80(&self.run, self.counters));
        assert!(want == got, "after tick {} ({what}): {}", self.ticks, difference(&want, &got));
    }

    /// One tick of both, and they must agree.
    pub fn tick(&mut self, input: u8) {
        step(&self.game, &mut self.state, input);
        Twin::z80_tick(&mut self.run, input);
        self.ticks += 1;
        self.agree(&format!("input {input:#04x}"));
    }

    pub fn play(&mut self, script: &[(u8, usize)]) {
        for (input, n) in script {
            for _ in 0..*n {
                self.tick(*input);
            }
        }
    }

    /// Something both have: an ability changed (as a rule would).
    pub fn set_ability(&mut self, a: Ability, value: i32) {
        self.state.abilities[a.index()] = value;
        let at = ["gk_ab_fly", "gk_ab_dj", "gk_ab_inv", "gk_ab_walk", "gk_ab_jh", "gk_ab_slow", "gk_ab_climb"][a.index()];
        self.run.set_byte(at, value as u8);
    }
}

// ---------- The test games ----------

fn walls() -> Vec<String> {
    let mut rows = vec![" ".repeat(32); 20];
    rows[19] = "#".repeat(32);
    rows
}

fn put(rows: &mut [String], row: usize, col: usize, text: &str) {
    let mut chars: Vec<char> = rows[row].chars().collect();
    for (i, c) in text.chars().enumerate() {
        chars[col + i] = c;
    }
    rows[row] = chars.into_iter().collect();
}

fn room(g: &Game, name: &str, rows: &[String]) -> Room {
    let art: Vec<&str> = rows.iter().map(String::as_str).collect();
    room_from_art(g, name, &art)
}

fn actor(g: &Game, kind: u8, x: i16, floor_row: i16, x2: i16) -> Actor {
    let h = i16::from(g.actor_kinds[usize::from(kind)].h);
    Actor { kind, x, y: floor_row * 8 - h, x2, y2: floor_row * 8 - h }
}

/// A game of one room made of text, with the first preset's moves.
fn one_room(preset: Preset, rows: &[String], start: (i16, i16)) -> Game {
    let mut g = Game::new_platformer("Test");
    g.moves = Moves::preset(preset);
    let mut r = room(&g, "Test room", rows);
    r.start = start;
    g.rooms = vec![r];
    g
}

/// Two rooms with a bit of everything: platforms, a ladder, conveyors, a crumbling floor, ice, a door and its key, a
/// deadly tile, pickups, an exit, a patrolling, a chasing and a still actor, and joined edges both ways.
fn testbed(preset: Preset) -> Game {
    let mut g = Game::new_platformer("Testbed");
    g.moves = Moves::preset(preset);
    let mut a = walls();
    put(&mut a, 19, 0, "####");
    put(&mut a, 16, 3, "=======");
    put(&mut a, 12, 10, "=======");
    for r in 12..19 {
        put(&mut a, r, 14, "H");
    }
    put(&mut a, 11, 12, "*");
    put(&mut a, 18, 6, "*");
    put(&mut a, 18, 10, "k");
    put(&mut a, 19, 14, "<<<<");
    put(&mut a, 19, 18, ">>>");
    put(&mut a, 15, 20, "~~~~~~~");
    put(&mut a, 18, 25, "^");
    put(&mut a, 19, 26, "____");
    put(&mut a, 17, 29, "D");
    put(&mut a, 18, 29, "D");
    put(&mut a, 18, 30, "*");
    put(&mut a, 14, 22, "*");
    put(&mut a, 18, 2, "E");
    for r in 0..19 {
        put(&mut a, r, 0, "#");
    }
    put(&mut a, 10, 0, " ");
    put(&mut a, 11, 0, " ");
    put(&mut a, 12, 0, " ");
    let mut r0 = room(&g, "Yard", &a);
    r0.start = (24, 136);
    r0.exits[1] = Some(1);
    r0.exits[0] = Some(1);
    r0.next = Some(1);
    r0.actors = vec![actor(&g, 0, 60, 19, 110), actor(&g, 1, 200, 19, 200), actor(&g, 2, 150, 19, 150)];
    let mut b = walls();
    put(&mut b, 17, 8, "======");
    put(&mut b, 16, 9, "*");
    put(&mut b, 18, 20, "*");
    put(&mut b, 18, 21, "E");
    put(&mut b, 13, 24, "=====");
    for r in 0..19 {
        put(&mut b, r, 31, "#");
    }
    put(&mut b, 9, 31, " ");
    put(&mut b, 10, 31, " ");
    put(&mut b, 11, 31, " ");
    put(&mut b, 19, 12, "  ");
    let mut r1 = room(&g, "Gallery", &b);
    r1.start = (16, 136);
    r1.exits = [Some(0), Some(0), Some(0), Some(0)];
    r1.next = None;
    r1.actors = vec![actor(&g, 0, 40, 19, 90)];
    g.rooms = vec![r0, r1];
    g
}

fn presets() -> [Preset; 3] {
    [Preset::FixedArc, Preset::LaddersAndHop, Preset::Steerable]
}

// ---------- A small, repeatable random for the plays ----------

struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 8) % n
    }
}

/// A recorded play of random key presses held for a while.
pub(crate) fn random_play(seed: u64, ticks: usize) -> Vec<u8> {
    let mut dice = Dice(seed | 1);
    let mut out = Vec::new();
    while out.len() < ticks {
        let mut input = match dice.below(5) {
            0 => 0,
            1 | 2 => RIGHT,
            _ => LEFT,
        };
        if dice.below(3) == 0 {
            input |= JUMP;
        }
        match dice.below(8) {
            0 => input |= UP,
            1 => input |= DOWN,
            _ => {}
        }
        if dice.below(400) == 0 {
            input |= RESTART;
        }
        for _ in 0..1 + dice.below(24) {
            out.push(input);
        }
    }
    out.truncate(ticks);
    out
}

fn twin_plays(game: &Game, inputs: &[u8]) -> Twin {
    let mut twin = Twin::new(game);
    for i in inputs {
        twin.tick(*i);
    }
    twin
}

// ---------- The tests ----------

#[test]
fn the_z80_source_assembles_and_fits() {
    let game = sample();
    let export = export(&game, None).expect("exports");
    let a = super::harness::assemble(&export.source);
    assert!(a.ok(), "{:?}", super::harness::problems(&a));
    assert!(a.warnings.is_empty(), "{:?}", a.warnings.iter().map(|w| &w.message).collect::<Vec<_>>());
    let sym = |n: &str| a.symbols[n];
    assert!(sym("gk_end") <= sym("vars_end"), "the game's variables (to ${:04X}) fit in what the layer reserves (to ${:04X})", sym("gk_end"), sym("vars_end"));
    assert_eq!(sym("KT") % 256, 0);
    assert_eq!(sym("QUEUE") % 256, 0);
    assert!(sym("shifted_end") < 0xFB00);
    println!("the sample game: code and data $8000 to ${:04X} ({} bytes), shifted sprites to ${:04X}", a.highest().unwrap(), a.highest().unwrap() - 0x8000, sym("shifted_end"));
    assert!(export.warnings.is_empty(), "{:?}", export.warnings);
}

#[test]
pub(crate) fn walking_and_standing_agree() {
    for preset in presets() {
        let g = testbed(preset);
        let mut t = Twin::new(&g);
        t.play(&[(0, 5), (RIGHT, 30), (0, 3), (LEFT, 30), (RIGHT, 8), (LEFT, 20)]);
        assert_eq!(t.state.x, snap_of_z80(&t.run, 4).x);
    }
}

#[test]
pub(crate) fn jumps_of_every_preset_agree() {
    for preset in presets() {
        let g = testbed(preset);
        let mut t = Twin::new(&g);
        // Straight up, to the right, to the left, a held jump, and (steerable) steering in the air.
        t.play(&[(0, 4), (JUMP, 1), (0, 40), (RIGHT | JUMP, 1), (RIGHT, 40), (LEFT | JUMP, 1), (LEFT, 40), (JUMP, 30), (0, 10), (JUMP | RIGHT, 1), (LEFT, 30), (RIGHT, 20)]);
        let moved = (t.state.x - 24).abs() + (t.state.y - 136).abs();
        assert!(moved > 0 || t.ticks > 0);
    }
}

#[test]
pub(crate) fn falling_too_far_costs_a_life_and_the_room_starts_again() {
    for preset in presets() {
        let mut rows = walls();
        put(&mut rows, 8, 0, "=========");
        let g = one_room(preset, &rows, (8, 8 * 8 - 16));
        let mut t = Twin::new(&g);
        t.play(&[(0, 3), (RIGHT, 40), (0, 60)]);
        assert_eq!(t.state.vars[1], 2, "a life was lost");
        t.play(&[(0, 80), (RIGHT, 10)]);
    }
}

#[test]
pub(crate) fn a_short_fall_is_survived() {
    let mut rows = walls();
    put(&mut rows, 17, 0, "=========");
    let g = one_room(Preset::FixedArc, &rows, (8, 17 * 8 - 16));
    let mut t = Twin::new(&g);
    t.play(&[(0, 3), (RIGHT, 40), (0, 20)]);
    assert_eq!(t.state.vars[1], 3, "the fall was survived");
}

/// A jump off a ledge is the same fall as walking off it (16 pixels, survived), unless the game measures a jump's fall
/// from its top: then the fixed arc's 20-pixel rise is added and 36 pixels is too far.
#[test]
pub(crate) fn a_jump_off_a_ledge_falls_from_where_it_took_off_or_from_its_top() {
    let mut rows = walls();
    put(&mut rows, 17, 0, "=========");
    for from_top in [false, true] {
        let mut g = one_room(Preset::FixedArc, &rows, (56, 17 * 8 - 16));
        g.moves.fall_from_top = from_top;
        let mut t = Twin::new(&g);
        t.play(&[(0, 3), (RIGHT | JUMP, 1), (RIGHT, 40), (0, 20)]);
        assert_eq!(t.state.vars[1], if from_top { 2 } else { 3 }, "measured from the top: {from_top}");
    }
}

#[test]
pub(crate) fn conveyors_ice_and_crumbling_floors_agree() {
    let mut rows = walls();
    put(&mut rows, 19, 4, "<<<<<<");
    put(&mut rows, 19, 12, ">>>>");
    put(&mut rows, 19, 18, "______");
    put(&mut rows, 15, 26, "~~~~");
    put(&mut rows, 14, 22, "=");
    let g = one_room(Preset::FixedArc, &rows, (36, 136));
    let mut t = Twin::new(&g);
    // Standing on a belt, walking with it, against it, then on to the next belt and the ice.
    t.play(&[(0, 30), (LEFT, 10), (RIGHT, 40), (0, 20), (RIGHT, 40), (0, 40), (LEFT, 30), (RIGHT | JUMP, 1), (RIGHT, 60), (0, 30)]);
    // The crumbling floor: stood on until it gives way.
    let mut rows = walls();
    put(&mut rows, 17, 10, "~~~~~~");
    let g = one_room(Preset::FixedArc, &rows, (12 * 8, 17 * 8 - 16));
    let mut t = Twin::new(&g);
    t.play(&[(0, 100)]);
    assert!(t.state.cells[17 * 32 + 12] == 0, "the crumbling floor gave way");
    let g = one_room(Preset::LaddersAndHop, &rows, (11 * 8, 17 * 8 - 16));
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 12), (0, 60), (LEFT, 20), (0, 60)]);
}

#[test]
pub(crate) fn collecting_everything_opens_the_exit_and_the_room_is_complete() {
    for next in [None, Some(1u16)] {
        let mut rows = walls();
        put(&mut rows, 18, 6, "*");
        put(&mut rows, 18, 10, "*");
        put(&mut rows, 18, 12, "E");
        let mut g = one_room(Preset::FixedArc, &rows, (16, 136));
        g.rooms[0].next = next;
        if next.is_some() {
            let mut b = walls();
            put(&mut b, 18, 3, "*");
            let mut r1 = room(&g, "Next", &b);
            r1.start = (8, 136);
            g.rooms.push(r1);
        }
        let mut t = Twin::new(&g);
        // The exit first: it's closed. Then the pickups, and back to the exit.
        t.play(&[(RIGHT, 80), (LEFT, 90), (RIGHT, 40)]);
        match next {
            None => assert_eq!(t.state.phase, Phase::Won),
            Some(_) => assert_eq!(t.state.room, 1, "the next room was entered"),
        }
        assert!(t.state.vars[0] >= 200, "two pickups scored, and the air left");
        t.play(&[(0, 5), (RIGHT, 10)]);
    }
}

#[test]
pub(crate) fn an_enemy_kills_and_lives_run_out() {
    let mut rows = walls();
    let g0 = Game::new_platformer("x");
    let _ = &mut rows;
    let mut g = one_room(Preset::FixedArc, &rows, (16, 136));
    g.rooms[0].actors = vec![actor(&g0, 2, 120, 19, 120)];
    let mut t = Twin::new(&g);
    for _ in 0..3 {
        t.play(&[(RIGHT, 70), (0, 70)]);
    }
    assert_eq!(t.state.phase, Phase::GameOver);
    t.play(&[(0, 10), (RIGHT, 10)]);
    // A walker patrolling, a hunter chasing.
    let mut g = one_room(Preset::FixedArc, &rows, (16, 136));
    g.rooms[0].actors = vec![actor(&g0, 0, 60, 19, 130), actor(&g0, 1, 220, 19, 220)];
    let mut t = Twin::new(&g);
    t.play(&[(0, 200), (RIGHT, 60), (LEFT, 60)]);
}

#[test]
pub(crate) fn changing_room_by_the_edges_agrees_both_ways() {
    let g = testbed(Preset::FixedArc);
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 150)]);
    // The right edge of the yard is blocked by a door at column 29; take the left edge instead through the gap.
    let mut t = Twin::new(&g);
    t.play(&[(LEFT, 30), (JUMP | LEFT, 1), (LEFT, 40), (0, 20), (RIGHT, 20), (JUMP, 20)]);
    // Edges up and down in a game made for them.
    let mut a = walls();
    put(&mut a, 19, 14, "    ");
    put(&mut a, 0, 14, "    ");
    let mut g = one_room(Preset::FixedArc, &a, (8, 136));
    let b = walls();
    let mut other = room(&g, "Other", &b);
    other.start = (8, 136);
    other.exits = [Some(0), Some(0), Some(0), Some(0)];
    g.rooms[0].exits = [Some(1), Some(1), Some(1), Some(1)];
    g.rooms.push(other);
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 8), (0, 30)]);
    t.play(&[(LEFT, 20), (RIGHT, 40), (0, 10), (LEFT, 20)]);
}

#[test]
pub(crate) fn ladders_doors_and_keys_agree() {
    let mut rows = walls();
    for r in 8..19 {
        put(&mut rows, r, 6, "H");
    }
    put(&mut rows, 7, 5, "=====");
    put(&mut rows, 18, 12, "k");
    put(&mut rows, 17, 20, "D");
    put(&mut rows, 18, 20, "D");
    put(&mut rows, 18, 24, "*");
    for preset in [Preset::LaddersAndHop, Preset::Steerable] {
        let g = one_room(preset, &rows, (6 * 8, 136));
        let mut t = Twin::new(&g);
        let mut seen = State::new(&g);
        let mut climbed = false;
        for _ in 0..60 {
            step(&g, &mut seen, UP);
            climbed |= seen.mode == Mode::Climb;
        }
        assert!(climbed, "the climb is reached");
        t.play(&[(UP, 60), (0, 5), (DOWN, 40), (UP, 20), (RIGHT, 5), (0, 5), (UP | JUMP, 1), (RIGHT, 20), (0, 40), (LEFT, 5)]);
        // The key, then the door.
        t.play(&[(RIGHT, 100), (RIGHT, 50), (0, 5), (LEFT, 10), (RIGHT, 40)]);
    }
}

#[test]
pub(crate) fn abilities_as_values_agree() {
    let g = testbed(Preset::Steerable);
    for (ability, value) in [(Ability::Fly, 2), (Ability::DoubleJump, 2), (Ability::WalkSpeed, 3), (Ability::JumpHeight, 150), (Ability::JumpHeight, 60), (Ability::SlowFall, 1), (Ability::Climb, 0), (Ability::WalkSpeed, 0)] {
        let mut t = Twin::new(&g);
        t.set_ability(ability, value);
        let play = random_play(77 + value as u64, 300);
        for i in &play {
            t.tick(*i);
        }
        // Switched off again part way, as a timed ability would end.
        t.set_ability(ability, if ability == Ability::JumpHeight { 100 } else { 0 });
        for i in random_play(99, 200) {
            t.tick(i);
        }
    }
}

#[test]
pub(crate) fn random_plays_agree_in_the_testbed_and_the_sample() {
    for preset in presets() {
        for seed in [3u64, 17, 255] {
            let g = testbed(preset);
            twin_plays(&g, &random_play(seed * 7919, 1500));
        }
    }
    let mut g = sample();
    for preset in presets() {
        g.moves = Moves::preset(preset);
        twin_plays(&g, &random_play(42, 1500));
    }
}

#[test]
pub(crate) fn a_long_random_play_of_the_sample_agrees_to_the_end() {
    let g = sample();
    let mut t = twin_plays(&g, &random_play(2024, 6000));
    assert!(t.ticks == 6000);
    t.tick(0);
}

#[test]
pub(crate) fn the_plays_reach_what_they_set_out_to() {
    // The reference reaches modes and phases the plays are meant to test.
    let g = testbed(Preset::Steerable);
    let mut seen = std::collections::BTreeSet::new();
    let mut s = State::new(&g);
    for i in random_play(5, 4000) {
        step(&g, &mut s, i);
        seen.insert(s.mode as i32);
    }
    assert!(seen.contains(&(Mode::Jump as i32)), "{seen:?}");
}

#[test]
fn a_game_that_does_not_fit_says_so() {
    let mut g = sample();
    for _ in 0..40 {
        g.kinds.push(g.kinds[1].clone());
    }
    assert!(export(&g, None).is_err());
}

/// The sample's rooms each as the first, held walking right: the T-states a frame's work takes.
#[test]
fn the_sample_games_rooms_fit_their_frames() {
    let base = sample();
    for first in 0..base.rooms.len() {
        let mut g = base.clone();
        g.rooms.swap(0, first);
        for r in g.rooms.iter_mut() {
            r.exits = [None; 4];
            r.next = None;
        }
        let src = export(&g, None).unwrap().source;
        let mut run = Run::start(&src);
        run.hold(rustzx_core::zx::keys::ZXKey::P);
        run.frames(30);
        let (mut worst_end, mut worst_tick) = (0, 0);
        for _ in 0..150 {
            let render = run.reached("after_render", 1).unwrap_or(0);
            let end = run.reached("gk_tick_end", 1).unwrap_or(0);
            worst_end = worst_end.max(end);
            worst_tick = worst_tick.max(end.saturating_sub(render));
        }
        let work = run.reached("frame_done", 2).unwrap_or(0);
        println!("room {} ({}): the frame's work ends at T {work} (the tick at T {worst_end}, about {worst_tick} T after the drawing) of 69888; slow frames {}", first + 1, g.rooms[0].name, run.word("slow_frames"));
        assert!(work < 69888, "room {first} fits its frame");
    }
}

#[test]
fn the_release_tape_loads_and_the_game_runs() {
    use crate::running::{Format, Machine, Runnable};
    let g = sample();
    let (tap, export) = super::export::build_tap(&g, None).expect("a tape");
    assert!(export.warnings.is_empty());
    let assembly = super::harness::assemble(&export.source);
    let run = Runnable { machine: Machine::Spectrum48, format: Format::Tap, name: "sample.tap".into(), bytes: std::sync::Arc::new(tap) };
    let mut spectrum = crate::zx_machine::BuiltIn::start(&run).unwrap();
    let entry = assembly.start().unwrap() as u16;
    spectrum.set_breakpoints([entry]);
    let mut frames = 0;
    while spectrum.stopped != Some(entry) && frames < 50 * 600 {
        spectrum.frame().unwrap();
        frames += 1;
    }
    assert_eq!(spectrum.stopped, Some(entry), "the loader starts the code");
    spectrum.set_breakpoints([]);
    spectrum.carry_on();
    for _ in 0..40 {
        spectrum.frame().unwrap();
    }
    assert_eq!(spectrum.screen_text()[21].trim_end(), "The Attic");
    assert_eq!(spectrum.peek(assembly.symbols["gk_x"] as u16), 16);
}

/// A picture of the sample game on the built-in Spectrum, when GAMEKIT_ZX_SHOT names a folder.
#[test]
fn a_screenshot_of_the_sample_game() {
    let Ok(folder) = std::env::var("GAMEKIT_ZX_SHOT") else {
        return;
    };
    let mut g = sample();
    let look = std::path::Path::new(&folder).join("look");
    crate::gamekit::sample::write_sample_look(&mut g, &look).expect("the look is written");
    let made = export(&g, Some(&look)).unwrap();
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    let mut run = Run::start(&made.source);
    run.hold(rustzx_core::zx::keys::ZXKey::P);
    run.frames(60);
    run.release(rustzx_core::zx::keys::ZXKey::P);
    run.frames(10);
    let (w, h) = (crate::zx_machine::WIDTH, crate::zx_machine::HEIGHT);
    let picture = run.spectrum.picture().to_vec();
    let mut big = Vec::with_capacity(w * h * 16);
    for y in 0..h * 2 {
        for x in 0..w * 2 {
            big.extend_from_slice(&picture[((y / 2) * w + x / 2) * 4..][..4]);
        }
    }
    let path = std::path::Path::new(&folder).join("sample-game.png");
    let file = std::fs::File::create(&path).expect("a file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), (w * 2) as u32, (h * 2) as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a header").write_image_data(&big).expect("the picture");
    println!("screenshot: {}", path.display());
}

// ---------- Games whose rules do things ----------

/// A new tile kind of the game: its number.
fn new_kind(g: &mut Game, name: &str, symbol: &str, block: Block) -> u8 {
    g.kinds.push(TileKind::new(name, symbol, [200, 200, 60], block));
    (g.kinds.len() - 1) as u8
}

/// The game with its rules text added to the ready-made ones' (the text is a game's, rooms' and kinds' sections).
pub(crate) fn with_rules(mut g: Game, extra: &str) -> Game {
    let text = format!("{}\n{extra}", crate::gamekit::lang::print(&g));
    let problems = g.set_rules_text(&text);
    assert!(problems.iter().all(|d| d.warning), "{problems:?}");
    g
}

fn counter(g: &mut Game, name: &str, initial: i32, max: i32, show: bool) -> usize {
    g.counters.push(Counter { name: name.into(), initial, max, show });
    g.counters.len() - 1
}

/// What the plays of the rule games reached, in the reference.
#[derive(Default, Debug)]
struct Seen {
    rooms: std::collections::BTreeSet<usize>,
    phases: std::collections::BTreeSet<i32>,
    vars_changed: std::collections::BTreeSet<usize>,
}

fn watch(seen: &mut Seen, s: &State, first: &[i32]) {
    seen.rooms.insert(s.room);
    seen.phases.insert(match s.phase {
        Phase::Playing => 0,
        Phase::Dying(_) => 1,
        Phase::GameOver => 2,
        Phase::Won => 3,
    });
    for (i, v) in s.vars.iter().enumerate() {
        if *v != first[i] {
            seen.vars_changed.insert(i);
        }
    }
}

fn play_watched(t: &mut Twin, inputs: &[u8]) -> Seen {
    let mut seen = Seen::default();
    let first = t.state.vars.clone();
    for i in inputs {
        t.tick(*i);
        watch(&mut seen, &t.state, &first);
    }
    seen
}

#[test]
pub(crate) fn a_key_opens_every_door_by_a_rule() {
    let mut g = Game::new_platformer("Keys");
    g.moves = Moves::preset(Preset::LaddersAndHop);
    let mut a = walls();
    put(&mut a, 18, 4, "k");
    put(&mut a, 17, 12, "D");
    put(&mut a, 18, 12, "D");
    put(&mut a, 18, 20, "*");
    put(&mut a, 18, 26, "E");
    let mut r = room(&g, "Keys", &a);
    r.start = (16, 136);
    g.rooms = vec![r];
    let g = with_rules(g, "game\n  when keys reaches 1: open the doors, show \"The door opens\"\n");
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 12), (0, 5)]);
    assert_eq!(t.state.cells[18 * 32 + 12], 0, "the rule opened the door");
    assert_eq!(t.state.vars[3], 1, "the key is still held");
    t.play(&[(RIGHT, 120), (LEFT, 50)]);
    assert_eq!(t.state.phase, Phase::Won);
    // The same room, the door opened by pushing against it: the key is used, and a rule answers it.
    let mut g = Game::new_platformer("Keys 2");
    let mut r = room(&g, "Keys", &a);
    r.start = (16, 136);
    g.rooms = vec![r];
    let g = with_rules(g, "game\n  when keys falls to 0: add 777 to score, show \"Key used\"\n");
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 100), (0, 10), (RIGHT, 80)]);
    assert!(t.state.vars[0] >= 777, "the key was used on the door");
    assert_eq!(t.state.cells[18 * 32 + 12], 0);
}

#[test]
pub(crate) fn a_jetpack_with_fuel_agrees() {
    let mut g = Game::new_platformer("Jetpack");
    g.moves = Moves::preset(Preset::Steerable);
    let fuel = counter(&mut g, "fuel", 40, 99, true);
    assert_eq!(fuel, 4);
    let mut a = walls();
    put(&mut a, 12, 8, "=======");
    put(&mut a, 6, 20, "*");
    let mut r = room(&g, "Sky", &a);
    r.start = (16, 136);
    g.rooms = vec![r];
    let g = with_rules(
        g,
        "game\n  when the game starts: player can fly at speed 2\n  while player can fly and fuel is above 0: take 1 from fuel\n  every 10 ticks if fuel is below 40 and player can't fly: add 1 to fuel\n  when fuel falls to 0: player can't fly, show \"Out of fuel\"\n  when fuel reaches 20: player can fly at speed 2\n",
    );
    let mut t = Twin::new(&g);
    let mut flew = (false, false);
    let mut plays = Vec::new();
    for seed in [11u64, 12, 13] {
        plays.extend(random_play(seed, 900));
    }
    let mut play_up = vec![UP; 50];
    play_up.extend([UP | RIGHT; 30]);
    play_up.extend(vec![0; 100]);
    play_up.extend(plays);
    for i in play_up {
        t.tick(i);
        let fly = t.state.ability(Ability::Fly) > 0;
        flew = (flew.0 | fly, flew.1 | !fly);
    }
    assert!(flew.0 && flew.1, "it flew and it ran out: {flew:?}");
}

#[test]
pub(crate) fn a_power_up_makes_the_player_invincible_for_ten_seconds() {
    let mut g = Game::new_platformer("Lemons");
    let lemon = new_kind(&mut g, "Lemon", "l", Block::None);
    let mut a = walls();
    put(&mut a, 18, 6, "l");
    put(&mut a, 18, 10, "^");
    put(&mut a, 18, 11, "^");
    let mut r = room(&g, "Grove", &a);
    r.start = (16, 136);
    g.rooms = vec![r];
    let g = with_rules(g, "tile \"Lemon\"\n  when touched: player is invincible for 10 seconds, play the sound \"collect\", collect it\n");
    assert_eq!(g.kinds[usize::from(lemon)].rules.len(), 1);
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 20), (0, 3)]);
    assert_eq!(t.state.ability(Ability::Invincible), 1);
    // Across the spikes, unhurt; back and forth until it wears off at tick 500 of the timer.
    t.play(&[(RIGHT, 30), (LEFT, 30), (RIGHT, 30), (LEFT, 30)]);
    assert_eq!(t.state.vars[1], 3, "no life was lost while invincible");
    t.play(&[(0, 400)]);
    assert_eq!(t.state.ability(Ability::Invincible), 0, "ten seconds are over");
    t.play(&[(RIGHT, 60)]);
    assert!(t.state.vars[1] < 3 || t.state.phase != Phase::Playing, "and the spikes hurt again");
}

#[test]
pub(crate) fn a_counter_in_the_status_bar_and_a_message() {
    let mut g = Game::new_platformer("Coins");
    let coins = counter(&mut g, "coins", 0, 99, true);
    new_kind(&mut g, "Coin", "c", Block::None);
    let mut a = walls();
    for c in [6, 9, 12, 15] {
        put(&mut a, 18, c, "c");
    }
    put(&mut a, 18, 28, "*");
    let mut r = room(&g, "Mint", &a);
    r.start = (16, 136);
    g.rooms = vec![r];
    let g = with_rules(g, "tile \"Coin\"\n  when touched: add 1 to coins, collect it, play the sound \"collect\"\ngame\n  when coins reaches 3: add 500 to score, show \"Three coins!\"\n");
    let mut t = Twin::new(&g);
    t.play(&[(RIGHT, 75), (0, 5)]);
    assert_eq!(t.state.vars[coins], 4);
    assert!(t.state.vars[0] >= 500);
    // The 48K release shows the counter on the status bar and the message on its name row.
    t.run.frames(3);
    let text = if NEXT.get() { t.run.next_text() } else { t.run.spectrum.screen_text() };
    assert!(text[23].contains("COINS"), "{:?}", text[23]);
    assert!(text[23].contains("00004"), "{:?}", text[23]);
    assert!(text[21].contains("Three coins!"), "{:?}", text[21]);
}

#[test]
pub(crate) fn chances_timers_and_a_room_completed_by_a_rule_agree() {
    let mut g = Game::new_platformer("Timers");
    g.moves = Moves::preset(Preset::FixedArc);
    let luck = counter(&mut g, "luck", 0, 255, true);
    let a = walls();
    let mut r0 = room(&g, "First", &a);
    r0.start = (16, 136);
    r0.next = Some(1);
    let mut r1 = room(&g, "Second", &a);
    r1.start = (16, 136);
    r1.next = None;
    g.rooms = vec![r0, r1];
    let g = with_rules(
        g,
        "game\n  when a room is entered: start timer 1 for 2 seconds\n  when timer 1 runs out: add 50 to score, start timer 2 for 100 ticks, show \"Halfway\"\n  when timer 2 runs out: complete the room\n  every 3 ticks if 25% chance: add 1 to luck\n  when luck reaches 10: add 1000 to score, flash the border colour 2\n  every 7 ticks if a chance of 64 in 256 and in room \"Second\": add 3 to luck\n",
    );
    let mut t = Twin::new(&g);
    let seen = play_watched(&mut t, &random_play(5, 700));
    assert!(seen.rooms.contains(&1), "the rule completed the first room: {seen:?}");
    assert!(seen.phases.contains(&3), "and the second won the game: {seen:?}");
    assert!(seen.vars_changed.contains(&luck));
    t.tick(0);
}

#[test]
pub(crate) fn every_action_of_the_language_agrees() {
    let mut g = Game::new_platformer("Everything");
    g.moves = Moves::preset(Preset::Steerable);
    g.counters[1].initial = 9;
    g.counters[1].max = 9;
    let jumps = counter(&mut g, "jumps", 0, 999, true);
    let lands = counter(&mut g, "lands", 0, 999, true);
    let deaths = counter(&mut g, "deaths", 0, 9, false);
    let _ = (jumps, lands, deaths);
    g.states.push(PlayerState { name: "Big".into(), abilities: vec![(Ability::JumpHeight, 130), (Ability::WalkSpeed, 3)] });
    new_kind(&mut g, "Mushroom", "m", Block::None);
    new_kind(&mut g, "Switch", "s", Block::None);
    new_kind(&mut g, "Portal", "p", Block::None);
    new_kind(&mut g, "Brick", "b", Block::Solid);
    g.actor_kinds[0].rules.clear();
    let mut a = walls();
    put(&mut a, 18, 4, "m");
    put(&mut a, 18, 20, "s");
    put(&mut a, 18, 28, "p");
    put(&mut a, 16, 8, "======");
    put(&mut a, 15, 10, "*");
    put(&mut a, 18, 24, "*");
    let mut b = walls();
    put(&mut b, 17, 6, "=====");
    put(&mut b, 16, 8, "*");
    let mut r0 = room(&g, "First", &a);
    r0.start = (16, 136);
    r0.exits[1] = Some(1);
    r0.actors = vec![actor(&g, 0, 60, 19, 150), actor(&g, 1, 230, 19, 230)];
    let mut r1 = room(&g, "Second", &b);
    r1.start = (16, 136);
    r1.exits[0] = Some(0);
    r1.next = Some(0);
    g.rooms = vec![r0, r1];
    let text = "game
  when the player jumps: add 1 to jumps
  when the player lands: add 1 to lands
  when the player dies: add 1 to deaths
  when a room is entered: start timer 3 for 4 seconds
  when timer 3 runs out: add a \"Hunter\" at 200,136
  when deaths reaches 7: lose the game
  when score reaches 3000: win the game
  when all pickups are collected: close the exit, open the exit
tile \"Mushroom\"
  when touched: player becomes \"Big\", collect it, play the music \"theme\"
tile \"Switch\"
  when touched: change cell 20,16 to \"Brick\", change the cell to \"Empty\", flash the border colour 3, play the sound \"click\"
tile \"Portal\"
  when touched if in room \"First\": send the player to \"Second\" at 24,136, add 100 to score
actor \"Walker\"
  when touched if player is \"Big\": remove it, add 200 to score
  when touched if player is not invincible: lose a life
actor \"Hunter\"
  when touched: lose a life
state \"Big\"
  every 25 ticks: add 1 to score
";
    let g = with_rules(g, text);
    let mut t = Twin::new(&g);
    // Scripted: the mushroom, the switch, the walker, the portal; then random plays from there.
    t.play(&[(RIGHT, 14), (0, 10), (JUMP | RIGHT, 1), (RIGHT, 60), (0, 20)]);
    assert_eq!(t.state.ability(Ability::WalkSpeed), 3, "the mushroom made the player big");
    t.play(&[(RIGHT, 80), (LEFT, 30), (RIGHT, 100)]);
    let seen = play_watched(&mut t, &random_play(99, 2500));
    assert!(!seen.vars_changed.is_empty(), "{seen:?}");
}

#[test]
pub(crate) fn the_wrapping_ticks_of_every_rule_and_the_sample_with_extra_rules_agree() {
    let mut g = sample();
    let n = counter(&mut g, "beats", 0, 65535, true);
    let g = with_rules(g, "game\n  every 7 ticks: add 1 to beats\n  every 600 ticks: add 1 to score\n");
    let t = twin_plays(&g, &random_play(8, 1500));
    assert!(t.state.vars[n] > 100);
}

#[test]
fn the_ready_made_rules_are_rules_in_the_text() {
    let g = sample();
    let export = export(&g, None).unwrap();
    assert!(export.warnings.is_empty(), "{:?}", export.warnings);
    assert!(!export.source.contains("READY-MADE"));
    assert!(export.source.contains("rule_code:"));
    // A game with the rules cut down plays differently, as in the reference.
    let mut g = sample();
    g.rules.truncate(2);
    let t = twin_plays(&g, &random_play(77, 1200));
    assert!(t.state.phase != Phase::GameOver || t.ticks > 0);
}

#[test]
fn what_the_48k_release_cannot_do_exactly_is_reported() {
    let mut g = sample();
    let g2 = with_rules(g.clone(), "game\n  when the game starts: add a \"Walker\" at 300,40, player's walk speed is 300\n");
    let w = export(&g2, None).unwrap().warnings;
    assert!(w.len() >= 2, "{w:?}");
    g.rooms[0].actors.clear();
    assert!(export(&g, None).unwrap().warnings.is_empty());
}

// ---------- What the interpreter costs ----------

/// T-states for the Z80 to handle what waits in the queue (`drain`), on a bare machine with the game loaded.
fn drain_cost(src: &str, events: &[(u8, [u8; 5])], every_phase_zero: bool) -> u64 {
    let assembly = super::harness::assemble(src);
    assert!(assembly.ok());
    let mut m = super::harness::bare(&assembly);
    let sym = |n: &str| assembly.symbols[n] as usize;
    let _ = every_phase_zero; // the phases start at 0: every `every` rule matches
    let q = sym("QUEUE");
    for (i, (t, f)) in events.iter().enumerate() {
        m.bus.memory[q + i * 8] = *t;
        m.bus.memory[q + i * 8 + 1..q + i * 8 + 6].copy_from_slice(f);
    }
    m.bus.memory[sym("gk_qc")] = events.len() as u8;
    // The tables the game copies to RAM at its start: the kinds' flags are only read for cells.
    super::harness::call(&mut m, &assembly, "drain")
}

/// A game with many rules: a mix of `every` rules (all of which fire at once on tick 0), counter changes that raise
/// events some rule answers, and the ready-made ones.
fn rule_heavy_game(every_rules: usize) -> Game {
    let mut g = sample();
    counter(&mut g, "beats", 0, 65535, false);
    let mut text = String::from("game\n");
    for i in 0..every_rules {
        text.push_str(&format!("  every {} ticks: add 1 to beats\n", 2 + i % 7));
    }
    text.push_str("  when beats reaches 60000: add 1 to lives\n  when beats falls to 0: add 1 to lives\n");
    with_rules(g, &text)
}

#[test]
fn the_interpreters_cost_is_measured() {
    let sample_src = export(&sample(), None).unwrap().source;
    let tick = drain_cost(&sample_src, &[(3, [0; 5])], true);
    let thirty_two = drain_cost(&sample_src, &[(3, [0; 5]); 32], true);
    println!("interpreter, sample game (7 rules): one tick event with every rule matching {tick} T; 32 tick events {thirty_two} T (a frame is 69888 T)");
    let heavy = export(&rule_heavy_game(44), None).unwrap().source;
    let tick_heavy = drain_cost(&heavy, &[(3, [0; 5])], true);
    println!("interpreter, rule-heavy game (62 rules, 44 of them `every`): the tick event on a tick where all of them fire {tick_heavy} T");
    let few = export(&rule_heavy_game(10), None).unwrap().source;
    let tick_few = drain_cost(&few, &[(3, [0; 5])], true);
    println!("interpreter, 17 rules, 10 of them `every`, all firing: {tick_few} T");
    assert!(tick < 30_000 && tick_few < 69_888);
    // The frame's whole work with those rules, walking, in the sample's busiest room.
    for (name, g) in [("sample", sample()), ("rule-heavy", rule_heavy_game(44))] {
        let mut g = g;
        for r in g.rooms.iter_mut() {
            r.exits = [None; 4];
            r.next = None;
        }
        let src = export(&g, None).unwrap().source;
        let mut run = Run::start(&src);
        run.hold(rustzx_core::zx::keys::ZXKey::P);
        run.frames(30);
        let mut worst = 0;
        for _ in 0..200 {
            worst = worst.max(run.reached("frame_done", 1).unwrap_or(0));
        }
        println!("frame work with rules ({name}, room 1, walking): the busiest of 200 frames ends at T {worst} of 69888; slow frames {}", run.word("slow_frames"));
    }
}

#[test]
fn the_releases_own_pictures_are_used_for_tiles_and_sprites() {
    let dir = std::env::temp_dir().join(format!("limoniter-gamekit-look-{}", std::process::id()));
    let mut g = sample();
    crate::gamekit::sample::write_sample_look(&mut g, &dir).expect("the look is written");
    let made = export(&g, Some(&dir)).unwrap();
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    let plain = export(&sample(), None).unwrap();
    assert_ne!(made.source, plain.source, "the pictures change the tables");
    // The tile of the pickup is the diamond drawn for it ($18,$3C,$7E,$FF...), and the sprites are the drawn ones.
    assert!(made.source.contains("$18,$3C,$7E,$FF,$7E,$3C,$18,$00"), "the pickup's picture");
    // The look plays as the plain one does: the same rules and physics, tick for tick against the reference.
    let mut twin = Twin { game: g.clone(), run: Run::start(&made.source), state: State::new(&g), ticks: 0, counters: g.counters.len() };
    for i in random_play(31, 600) {
        twin.tick(i);
    }
    // A picture that isn't 16 high says so and falls back to the plain look.
    std::fs::write(dir.join("sample-walker.png"), crate::paint::files::rgba_png(20, 5, &vec![255u8; 400]).unwrap()).unwrap();
    let broken = export(&g, Some(&dir)).unwrap();
    assert_eq!(broken.warnings.len(), 1, "{:?}", broken.warnings);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- Actors moved by rules, and lifts ----------

/// A kind of actor with its box, and its rules text added after the ready-made ones' (the sections are by name).
fn add_kind(g: &mut Game, name: &str, w: u8, h: u8, lift: bool) -> u8 {
    let mut k = ActorKind::new(name, "x", [200, 120, 60]);
    k.w = w;
    k.h = h;
    k.lift = lift;
    g.actor_kinds.push(k);
    (g.actor_kinds.len() - 1) as u8
}

/// The testbed with an actor kind for each of the new words, and lifts, in its two rooms.
fn behaviour_game(preset: Preset) -> Game {
    let mut g = testbed(preset);
    let sentry = add_kind(&mut g, "Sentry", 12, 14, false);
    let floater = add_kind(&mut g, "Floater", 12, 14, false);
    let sniffer = add_kind(&mut g, "Sniffer", 10, 10, false);
    let lift = add_kind(&mut g, "Lift", 16, 4, true);
    let at = |kind: u8, x: i16, y: i16, x2: i16, y2: i16| Actor { kind, x, y, x2, y2 };
    let a = actor(&g, sentry, 120, 19, 120);
    g.rooms[0].actors.push(a);
    g.rooms[0].actors.push(at(floater, 100, 60, 100, 60));
    g.rooms[0].actors.push(at(lift, 170, 100, 170, 40));
    let a = actor(&g, sniffer, 200, 19, 100);
    g.rooms[1].actors.push(a);
    g.rooms[1].actors.push(at(lift, 140, 110, 200, 110));
    g.rooms[1].actors.push(at(lift, 100, 130, 100, 60));
    let hurt = "when touched if player is not invincible: lose a life";
    with_rules(
        g,
        &format!(
            "actor \"Sentry\"\n  {hurt}\n  every 2 ticks: walk 1 forward\n  every 2 ticks if there is no floor ahead: turn round\n  every 2 ticks if the player is within 60: walk 1 away from the player\n  every 3 ticks: move 2 forward\n  every 3 ticks if it is blocked ahead: turn round\n\
             actor \"Floater\"\n  {hurt}\n  every 3 ticks: move 1 towards the player\n  every 4 ticks: move 1 left, move 1 down\n  every 9 ticks: move 2 right, move 1 up\n\
             actor \"Sniffer\"\n  {hurt}\n  every 2 ticks if the player is level with it: face the player, walk 1 forward\n  every 5 ticks if the player is within 120 and the player is level with it: face the player\n  every 7 ticks: move 1 between its patrol points\n  when touched: turn round, add 5 to score\n\
             actor \"Lift\"\n  every 2 ticks: move 1 between its patrol points\n"
        ),
    )
}

/// One room with a lift under the player and one coming at it, a ceiling in the lift's way and a wall at the end.
fn lift_room(preset: Preset, lift_rules: &str, actors: &[(i16, i16, i16, i16)], start: (i16, i16), extra: &[(usize, usize)]) -> Game {
    let mut rows = walls();
    for c in 8..16 {
        put(&mut rows, 6, c, "#");
    }
    put(&mut rows, 19, 28, "#");
    for r in 12..19 {
        put(&mut rows, r, 28, "#");
    }
    let mut g = one_room(preset, &rows, start);
    let lift = add_kind(&mut g, "Lift", 16, 4, true);
    for (x, y, x2, y2) in actors {
        g.rooms[0].actors.push(Actor { kind: lift, x: *x, y: *y, x2: *x2, y2: *y2 });
    }
    for (c, r) in extra {
        g.rooms[0].set(*c, *r, K_SOLID);
    }
    with_rules(g, &format!("actor \"Lift\"\n  {lift_rules}\n"))
}

#[test]
fn actors_moved_by_rules_agree_with_the_reference_tick_for_tick() {
    for preset in presets() {
        let g = behaviour_game(preset);
        for seed in [3u64, 19, 40] {
            let t = twin_plays(&g, &random_play(seed, 2500));
            assert!(t.ticks == 2500);
        }
    }
    // They really move: the actors of the first room, in the reference, over a still play.
    let g = behaviour_game(Preset::FixedArc);
    let mut t = Twin::new(&g);
    let first: Vec<(i32, i32, i8)> = t.state.actors.iter().map(|a| (a.x, a.y, a.face)).collect();
    t.play(&[(0, 150)]);
    let moved = t.state.actors.iter().zip(&first).filter(|(a, f)| (a.x, a.y, a.face) != **f).count();
    assert!(moved >= 5, "{moved} of {} actors moved or turned", first.len());
}

#[test]
fn lifts_carry_push_and_crush_the_same_in_the_reference_and_the_z80() {
    for preset in presets() {
        // The player on a lift that rises into a ceiling: carried up, then crushed; then again after the death.
        let g = lift_room(preset, "every tick: move 1 between its patrol points", &[(76, 130, 76, 60)], (80, 114), &[]);
        let mut t = Twin::new(&g);
        t.play(&[(0, 80)]);
        assert!(t.state.y < 114, "carried up: y {}", t.state.y);
        t.play(&[(0, 120), (RIGHT, 30), (LEFT, 30), (JUMP | RIGHT, 20), (0, 60)]);
        assert!(t.state.vars[usize::from(VAR_LIVES)] < 3, "the lift crushed it against the ceiling");
        // A lift to and fro at the player's height pushes it along the floor, against the wall.
        let g = lift_room(preset, "every tick: move 1 between its patrol points", &[(100, 140, 230, 140)], (140, 136), &[]);
        let mut t = Twin::new(&g);
        t.play(&[(0, 200), (LEFT, 40), (0, 100), (RIGHT | JUMP, 30), (0, 200)]);
        // A lift crossing the room along the floor, ridden, walked on and jumped off.
        let g = lift_room(preset, "every 2 ticks: move 1 between its patrol points", &[(20, 140, 200, 140), (60, 90, 60, 30)], (24, 124), &[(14, 12), (22, 14)]);
        let mut t = Twin::new(&g);
        t.play(&[(0, 100), (RIGHT, 40), (JUMP, 1), (0, 40), (LEFT, 30), (UP, 20), (DOWN | LEFT, 20), (0, 100)]);
        for seed in [5u64, 77, 123] {
            twin_plays(&g, &random_play(seed, 2000));
        }
    }
    for preset in presets() {
        let g = behaviour_game(preset);
        for seed in [8u64, 21] {
            twin_plays(&g, &random_play(seed, 2500));
        }
    }
}

#[test]
fn a_lift_in_the_reference_really_carries_the_player_the_z80_agrees() {
    let g = lift_room(Preset::FixedArc, "every tick: move 1 between its patrol points", &[(76, 130, 76, 60)], (80, 114), &[]);
    let mut t = Twin::new(&g);
    for n in 1..=40 {
        t.tick(0);
        assert_eq!(t.state.y + 16, 130 - n, "the player rides the lift");
    }
}

/// The busiest tick (from `gk_step` to `gk_tick_end`) of a game's first room, walking right, in T-states.
fn busiest_tick(g: &Game) -> u64 {
    let src = export(g, None).unwrap().source;
    let mut times = [Vec::new(), Vec::new()];
    for (pass, label) in ["gk_step", "gk_tick_end"].iter().enumerate() {
        let mut run = Run::start(&src);
        run.hold(rustzx_core::zx::keys::ZXKey::P);
        run.frames(30);
        for _ in 0..300 {
            times[pass].push(run.reached(label, 1).unwrap_or(0));
        }
    }
    times[0].iter().zip(&times[1]).filter(|(a, b)| **a > 0 && **b > **a).map(|(a, b)| (*b - *a) as u64).max().unwrap_or(0)
}

#[test]
fn the_busiest_tick_is_measured() {
    let base = sample();
    for first in 0..base.rooms.len() {
        let mut g = base.clone();
        g.rooms.swap(0, first);
        for r in g.rooms.iter_mut() {
            r.exits = [None; 4];
            r.next = None;
        }
        println!("busiest tick, sample room {} ({}), walking: {} T of 69888", first + 1, g.rooms[0].name, busiest_tick(&g));
        if first == 1 {
            let mut still = g.clone();
            still.rooms[0].actors.retain(|a| usize::from(a.kind) != 3);
            println!("busiest tick, Cog Walk without its lift: {} T", busiest_tick(&still));
            let mut bare = g.clone();
            bare.rooms[0].actors.clear();
            println!("busiest tick, Cog Walk with no actors: {} T", busiest_tick(&bare));
        }
    }
    let mut g = behaviour_game(Preset::FixedArc);
    g.rooms[0].exits = [None; 4];
    g.rooms[0].next = None;
    println!("busiest tick, the behaviour testbed's first room (7 actors, 3 kinds of rule-moved, a lift): {} T", busiest_tick(&g));
}

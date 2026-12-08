//! The reference simulator: pure, deterministic, whole pixels, 50 ticks a second, `step(&Game, &mut State, input)`.
//! GAMEKIT-RULES.md is its exact definition; every runtime is tested against it.

use super::game::*;
use super::bytecode::*;
use super::rules::*;

pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const UP: u8 = 4;
pub const DOWN: u8 = 8;
pub const JUMP: u8 = 16;
#[allow(dead_code)]
pub const USE: u8 = 32;
/// Not a key: starts the room again (a replay has to carry that too).
pub const RESTART: u8 = 128;

/// Ticks the player is shown dying before the room starts again or the game ends.
pub const DYING_TICKS: u16 = 50;
/// The most events handled in a tick (the rest are dropped).
pub const MAX_EVENTS: usize = 32;
pub const MAX_TIMED: usize = 8;
pub const MAX_ACTORS: usize = 16;
pub const MAX_CRUMBLING: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Ground,
    Jump,
    Fall,
    Climb,
    Fly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Playing,
    /// Ticks left of dying.
    Dying(u16),
    GameOver,
    Won,
}

/// What a tick asks the machine to show or play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Sound(String),
    Music(String),
    Message(String),
    Border(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorState {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    /// +1 towards (x2, y2), -1 back.
    pub dir: i8,
    /// Which way it faces along x: +1 right, -1 left (the start is towards the other end's side).
    pub face: i8,
    pub alive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TimedAbility {
    ability: Ability,
    old: i32,
    ticks: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctx {
    None,
    Cell(usize, u8),
    Actor(usize, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Tick,
    Event(Event),
    Cross { var: VarId, old: i32, new: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Raised {
    what: What,
    ctx: Ctx,
}

/// What happened inside a tick, kept only while `State::log` is on (for Play's trace; it changes nothing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Logged {
    /// An event was handled.
    Event(Event),
    /// A counter went across a line some rule watches: from, to.
    Crossed { var: VarId, old: i32, new: i32 },
    /// A rule ran: its place in the compiled rule table (the order the rules are written in).
    Rule(usize),
}

#[derive(Clone, Debug)]
pub struct State {
    /// Whether to note what happens in `logged` (off, unless Play's trace wants it).
    pub log: bool,
    pub logged: Vec<Logged>,
    pub room: usize,
    pub cells: Vec<u8>,
    /// Cells being stood on that give way: (cell, ticks stood).
    pub crumbling: Vec<(u16, u8)>,
    pub x: i32,
    pub y: i32,
    pub facing: i8,
    pub mode: Mode,
    pub jump_i: usize,
    pub air_dir: i8,
    pub fall_from: i32,
    pub jumps_left: i32,
    pub slide: i8,
    pub abilities: [i32; ABILITIES.len()],
    timed: Vec<TimedAbility>,
    pub pstate: u8,
    pub vars: Vec<i32>,
    pub timers: [u16; MAX_TIMERS],
    pub actors: Vec<ActorState>,
    pub exit_open: bool,
    pub pickups_left: u16,
    pub tick: u32,
    pub phase: Phase,
    pub rng: u16,
    pub prev_input: u8,
    pub effects: Vec<Effect>,
    queue: Vec<Raised>,
    pending_death: bool,
    pending_complete: bool,
    pending_win: bool,
    pending_lose: bool,
    pending_teleport: Option<(usize, i32, i32)>,
    exit_side: Option<usize>,
    /// The game's rules, compiled (they are not changed while it plays).
    program: std::sync::Arc<Program>,
}

impl State {
    /// The game at its start: the first room, the counters at their initial values, GameStart and RoomEntered run.
    pub fn new(g: &Game) -> State {
        let mut s = State {
            log: false,
            logged: Vec::new(),
            room: 0,
            cells: g.rooms[0].cells.clone(),
            crumbling: Vec::new(),
            x: 0,
            y: 0,
            facing: 1,
            mode: Mode::Ground,
            jump_i: 0,
            air_dir: 0,
            fall_from: 0,
            jumps_left: 0,
            slide: 0,
            abilities: base_abilities(g),
            timed: Vec::new(),
            pstate: 0,
            vars: g.counters.iter().map(|c| c.initial).collect(),
            timers: [0; MAX_TIMERS],
            actors: Vec::new(),
            exit_open: false,
            pickups_left: 0,
            tick: 0,
            phase: Phase::Playing,
            rng: g.seed,
            prev_input: 0,
            effects: Vec::new(),
            queue: Vec::new(),
            pending_death: false,
            pending_complete: false,
            pending_win: false,
            pending_lose: false,
            pending_teleport: None,
            exit_side: None,
            program: std::sync::Arc::new(compile(g).unwrap_or_default()),
        };
        s.raise(What::Event(Event::GameStart), Ctx::None);
        drain(g, &mut s);
        enter_room(g, &mut s, 0, None);
        outcomes(g, &mut s);
        s
    }

    fn raise(&mut self, what: What, ctx: Ctx) {
        if self.queue.len() < MAX_EVENTS * 2 {
            self.queue.push(Raised { what, ctx });
        }
    }

    pub fn ability(&self, a: Ability) -> i32 {
        self.abilities[a.index()]
    }

    /// A number standing for everything a replay must agree on (FNV-1a).
    #[allow(dead_code)]
    pub fn digest(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut put = |v: i64| {
            for b in v.to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
            }
        };
        put(self.room as i64);
        put(i64::from(self.x));
        put(i64::from(self.y));
        put(self.mode as i64);
        for v in &self.vars {
            put(i64::from(*v));
        }
        for a in &self.actors {
            put(i64::from(a.x));
            put(i64::from(a.y));
            put(i64::from(a.alive));
        }
        for c in &self.cells {
            put(i64::from(*c));
        }
        put(i64::from(self.tick));
        put(i64::from(self.rng));
        put(match self.phase {
            Phase::Playing => 0,
            Phase::Dying(n) => 1000 + i64::from(n),
            Phase::GameOver => 2,
            Phase::Won => 3,
        });
        h
    }
}

fn base_abilities(g: &Game) -> [i32; ABILITIES.len()] {
    let mut a = [0; ABILITIES.len()];
    a[Ability::WalkSpeed.index()] = i32::from(g.moves.walk_speed);
    a[Ability::JumpHeight.index()] = 100;
    a[Ability::Climb.index()] = i32::from(g.moves.climb);
    a
}

// ---------- Cells ----------

fn kind_at<'a>(g: &'a Game, s: &State, col: i32, row: i32) -> &'a TileKind {
    if (0..ROOM_W as i32).contains(&col) && (0..ROOM_H as i32).contains(&row) {
        &g.kinds[usize::from(s.cells[row as usize * ROOM_W + col as usize])]
    } else {
        &g.kinds[0]
    }
}

/// The cells a box overlaps: (first column, last column, first row, last row).
fn cells_of(x: i32, y: i32, w: i32, h: i32) -> (i32, i32, i32, i32) {
    (x.div_euclid(CELL), (x + w - 1).div_euclid(CELL), y.div_euclid(CELL), (y + h - 1).div_euclid(CELL))
}

fn hits_solid(g: &Game, s: &State, x: i32, y: i32) -> bool {
    let (c0, c1, r0, r1) = cells_of(x, y, PLAYER_W, PLAYER_H);
    (r0..=r1).any(|r| (c0..=c1).any(|c| kind_at(g, s, c, r).block == Block::Solid))
}

/// Whether a cell holds the player up from above: solid or platform, or the top of a ladder.
fn supports(g: &Game, s: &State, col: i32, row: i32) -> bool {
    let k = kind_at(g, s, col, row);
    k.block != Block::None || (k.climb && !kind_at(g, s, col, row - 1).climb)
}

/// Whether a lift is under the box at (x, y): its top is where the feet are and it is under some of the box's width.
fn lift_under(g: &Game, s: &State, x: i32, y: i32) -> bool {
    s.actors.iter().any(|a| {
        let k = &g.actor_kinds[usize::from(a.kind)];
        a.alive && k.lift && a.y == y + PLAYER_H && x < a.x + i32::from(k.w) && a.x < x + PLAYER_W
    })
}

/// Standing on a cell, or on a lift.
fn grounded(g: &Game, s: &State, x: i32, y: i32) -> bool {
    cell_grounded(g, s, x, y) || lift_under(g, s, x, y)
}

fn cell_grounded(g: &Game, s: &State, x: i32, y: i32) -> bool {
    let feet = y + PLAYER_H;
    if feet % CELL != 0 || feet / CELL >= ROOM_H as i32 {
        return false;
    }
    let (c0, c1, _, _) = cells_of(x, y, PLAYER_W, PLAYER_H);
    (c0..=c1).any(|c| supports(g, s, c, feet / CELL))
}

fn set_cell(g: &Game, s: &mut State, idx: usize, kind: u8) {
    if idx >= s.cells.len() || usize::from(kind) >= g.kinds.len() {
        return;
    }
    let old = &g.kinds[usize::from(s.cells[idx])];
    let new = &g.kinds[usize::from(kind)];
    s.cells[idx] = kind;
    if old.pickup && !new.pickup {
        s.pickups_left = s.pickups_left.saturating_sub(1);
        if s.pickups_left == 0 {
            s.raise(What::Event(Event::AllPickupsCollected), Ctx::None);
        }
    } else if new.pickup && !old.pickup {
        s.pickups_left += 1;
    }
}

fn set_var(g: &Game, s: &mut State, var: VarId, value: i32) {
    let i = usize::from(var);
    let Some(c) = g.counters.get(i) else { return };
    let new = value.clamp(0, c.max);
    let old = s.vars[i];
    s.vars[i] = new;
    if new != old {
        s.raise(What::Cross { var, old, new }, Ctx::None);
    }
}

// ---------- Moving the player ----------

/// One pixel sideways; false when blocked (by a solid, a door without a key, or the edge of the room).
fn move_x(g: &Game, s: &mut State, dir: i32) -> bool {
    let nx = s.x + dir;
    if nx < 0 || nx + PLAYER_W > PIX_W {
        let side = if dir < 0 { 0 } else { 1 };
        if g.rooms[s.room].exits[side].is_some() && s.exit_side.is_none() {
            s.exit_side = Some(side);
        }
        return false;
    }
    if hits_solid(g, s, nx, s.y) {
        push_doors(g, s, nx, s.y);
        return false;
    }
    s.x = nx;
    true
}

/// A door pushed against opens, using a key.
fn push_doors(g: &Game, s: &mut State, x: i32, y: i32) {
    let (c0, c1, r0, r1) = cells_of(x, y, PLAYER_W, PLAYER_H);
    let mut doors = Vec::new();
    for r in r0..=r1 {
        for c in c0..=c1 {
            if kind_at(g, s, c, r).door && kind_at(g, s, c, r).block == Block::Solid {
                doors.push(r as usize * ROOM_W + c as usize);
            }
        }
    }
    if !doors.is_empty() && s.vars[usize::from(VAR_KEYS)] > 0 {
        let keys = s.vars[usize::from(VAR_KEYS)] - 1;
        set_var(g, s, VAR_KEYS, keys);
        for d in doors {
            set_cell(g, s, d, K_EMPTY);
        }
    }
}

/// One pixel up or down; false when blocked. `free` is flying: only solids stop it.
fn move_y(g: &Game, s: &mut State, dir: i32, free: bool) -> bool {
    let ny = s.y + dir;
    if ny < 0 {
        if g.rooms[s.room].exits[2].is_some() && s.exit_side.is_none() {
            s.exit_side = Some(2);
        }
        return false;
    }
    if ny + PLAYER_H > PIX_H {
        if g.rooms[s.room].exits[3].is_some() {
            if s.exit_side.is_none() {
                s.exit_side = Some(3);
            }
        } else {
            // Out of the bottom with nowhere to go.
            s.raise(What::Event(Event::FellTooFar), Ctx::None);
            s.y = PIX_H - PLAYER_H;
        }
        return false;
    }
    if dir > 0 && !free && grounded(g, s, s.x, s.y) {
        return false;
    }
    if hits_solid(g, s, s.x, ny) {
        return false;
    }
    s.y = ny;
    true
}

fn input_dir(input: u8) -> i32 {
    i32::from(input & RIGHT != 0) - i32::from(input & LEFT != 0)
}

fn land(g: &Game, s: &mut State) {
    let dist = s.y - s.fall_from;
    s.mode = Mode::Ground;
    s.jumps_left = s.ability(Ability::DoubleJump);
    s.air_dir = 0;
    s.raise(What::Event(Event::Landed), Ctx::None);
    if dist > i32::from(g.moves.max_fall) {
        s.raise(What::Event(Event::FellTooFar), Ctx::None);
    }
}

/// The jump table's number for a tick: the rising part scaled by the jump height ability, whole numbers, towards 0.
fn jump_dy(g: &Game, s: &State) -> i32 {
    let t = i32::from(g.moves.jump[s.jump_i.min(g.moves.jump.len() - 1)]);
    let mut dy = if t < 0 { t * s.ability(Ability::JumpHeight) / 100 } else { t };
    let slow = s.ability(Ability::SlowFall);
    if slow > 0 && dy > slow {
        dy = slow;
    }
    dy
}

fn apex(g: &Game) -> usize {
    g.moves.jump.iter().position(|d| *d >= 0).unwrap_or(g.moves.jump.len())
}

fn ladder_ok(g: &Game, s: &State, up: bool) -> bool {
    let col = (s.x + PLAYER_W / 2).div_euclid(CELL);
    let row = if up { (s.y + PLAYER_H - 1).div_euclid(CELL) } else { (s.y + PLAYER_H).div_euclid(CELL) };
    kind_at(g, s, col, row).climb
}

fn player(g: &Game, s: &mut State, input: u8) {
    let dir = input_dir(input);
    let walk = s.ability(Ability::WalkSpeed).max(0);
    if dir != 0 {
        s.facing = dir as i8;
    }
    let fly = s.ability(Ability::Fly);
    if fly > 0 && s.mode != Mode::Fly {
        s.mode = Mode::Fly;
    } else if fly <= 0 && s.mode == Mode::Fly {
        s.mode = Mode::Fall;
        s.fall_from = s.y;
        s.air_dir = 0;
    }
    let pressed = input & JUMP != 0 && s.prev_input & JUMP == 0;
    // A jump in the air, if the player has one to spare.
    if pressed && matches!(s.mode, Mode::Jump | Mode::Fall) && s.jumps_left > 0 {
        s.jumps_left -= 1;
        s.mode = Mode::Jump;
        s.jump_i = 0;
        s.air_dir = if g.moves.steer { dir as i8 } else { s.air_dir };
        s.raise(What::Event(Event::Jumped), Ctx::None);
    }
    if s.mode == Mode::Ground {
        if !grounded(g, s, s.x, s.y) {
            s.mode = Mode::Fall;
            s.fall_from = s.y;
            s.air_dir = 0;
        } else if input & JUMP != 0 {
            s.mode = Mode::Jump;
            s.jump_i = 0;
            s.air_dir = dir as i8;
            s.fall_from = s.y;
            s.jumps_left = s.ability(Ability::DoubleJump);
            s.raise(What::Event(Event::Jumped), Ctx::None);
        } else if s.ability(Ability::Climb) > 0 && (input & (UP | DOWN) != 0) && try_grab(g, s, input) {
            s.mode = Mode::Climb;
        }
    }
    match s.mode {
        Mode::Ground => walk_on_ground(g, s, dir, walk),
        Mode::Jump => {
            let d = if g.moves.steer { dir } else { i32::from(s.air_dir) };
            for _ in 0..walk {
                if d != 0 {
                    move_x(g, s, d);
                }
            }
            let dy = jump_dy(g, s);
            s.jump_i += 1;
            let mut landed = false;
            for _ in 0..dy.abs() {
                if !move_y(g, s, dy.signum(), false) {
                    if dy < 0 {
                        s.jump_i = apex(g);
                    } else {
                        landed = true;
                    }
                    break;
                }
            }
            if dy <= 0 && g.moves.fall_from_top {
                s.fall_from = s.y;
            }
            if landed || (dy >= 0 && grounded(g, s, s.x, s.y)) {
                land(g, s);
            }
        }
        Mode::Fall => {
            let d = if g.moves.steer { dir } else { i32::from(s.air_dir) };
            for _ in 0..walk {
                if d != 0 {
                    move_x(g, s, d);
                }
            }
            let mut speed = i32::from(g.moves.fall_speed);
            let slow = s.ability(Ability::SlowFall);
            if slow > 0 && speed > slow {
                speed = slow;
            }
            let mut landed = false;
            for _ in 0..speed {
                if !move_y(g, s, 1, false) {
                    landed = true;
                    break;
                }
            }
            if landed || grounded(g, s, s.x, s.y) {
                land(g, s);
            }
        }
        Mode::Climb => climb(g, s, input, dir),
        Mode::Fly => {
            for _ in 0..fly {
                if dir != 0 {
                    move_x(g, s, dir);
                }
                let v = i32::from(input & DOWN != 0) - i32::from(input & UP != 0);
                if v != 0 {
                    move_y(g, s, v, true);
                }
            }
        }
    }
    // Crumbling floors under a player standing on them.
    if matches!(s.mode, Mode::Ground | Mode::Climb) && cell_grounded(g, s, s.x, s.y) {
        crumble(g, s);
    }
}

/// Takes hold of a ladder at the player's middle, if there's one to go the way asked.
fn try_grab(g: &Game, s: &mut State, input: u8) -> bool {
    let up = input & UP != 0;
    if !ladder_ok(g, s, up) {
        return false;
    }
    let col = (s.x + PLAYER_W / 2).div_euclid(CELL);
    let snapped = col * CELL;
    if snapped != s.x && hits_solid(g, s, snapped, s.y) {
        return false;
    }
    s.x = snapped;
    true
}

fn climb(g: &Game, s: &mut State, input: u8, dir: i32) {
    let on = ladder_ok(g, s, true) || ladder_ok(g, s, false);
    let stand = grounded(g, s, s.x, s.y);
    if input & JUMP != 0 || !on || (dir != 0 && stand) {
        if input & JUMP != 0 && on {
            s.mode = Mode::Jump;
            s.jump_i = 0;
            s.air_dir = dir as i8;
            s.fall_from = s.y;
            s.jumps_left = s.ability(Ability::DoubleJump);
            s.raise(What::Event(Event::Jumped), Ctx::None);
        } else if stand {
            s.mode = Mode::Ground;
        } else {
            s.mode = Mode::Fall;
            s.fall_from = s.y;
            s.air_dir = 0;
        }
        return;
    }
    let v = i32::from(input & DOWN != 0) - i32::from(input & UP != 0);
    for _ in 0..g.moves.climb_speed {
        if v < 0 && ladder_ok(g, s, true) {
            move_y(g, s, -1, true);
        } else if v > 0 && ladder_ok(g, s, false) {
            move_y(g, s, 1, true);
        }
    }
}

fn walk_on_ground(g: &Game, s: &mut State, dir: i32, walk: i32) {
    let feet = s.y + PLAYER_H;
    let (c0, c1, _, _) = cells_of(s.x, s.y, PLAYER_W, PLAYER_H);
    // Only a cell the feet are on holds anything: a lift's top is not on the grid.
    let under: Vec<i32> = if cell_grounded(g, s, s.x, s.y) { (c0..=c1).filter(|c| supports(g, s, *c, feet / CELL)).collect() } else { Vec::new() };
    let ice = under.iter().any(|c| kind_at(g, s, *c, feet / CELL).slippery);
    let mut d = dir;
    if ice {
        if dir != 0 {
            s.slide = dir as i8;
        } else {
            d = i32::from(s.slide);
        }
    } else {
        s.slide = 0;
    }
    for _ in 0..walk {
        if d != 0 && !move_x(g, s, d) {
            s.slide = 0;
        }
    }
    let belt = under.iter().map(|c| kind_at(g, s, *c, feet / CELL).conveyor).find(|v| *v != 0).unwrap_or(0);
    for _ in 0..belt.abs() {
        move_x(g, s, i32::from(belt.signum()));
    }
}

fn crumble(g: &Game, s: &mut State) {
    let feet = s.y + PLAYER_H;
    let (c0, c1, _, _) = cells_of(s.x, s.y, PLAYER_W, PLAYER_H);
    for c in c0..=c1 {
        if !supports(g, s, c, feet / CELL) {
            continue;
        }
        let idx = (feet / CELL) as usize * ROOM_W + c as usize;
        let limit = g.kinds[usize::from(s.cells[idx])].crumble;
        if limit == 0 {
            continue;
        }
        let at = match s.crumbling.iter().position(|(i, _)| usize::from(*i) == idx) {
            Some(at) => at,
            None if s.crumbling.len() < MAX_CRUMBLING => {
                s.crumbling.push((idx as u16, 0));
                s.crumbling.len() - 1
            }
            None => continue,
        };
        s.crumbling[at].1 += 1;
        if s.crumbling[at].1 >= limit {
            s.crumbling.remove(at);
            set_cell(g, s, idx, K_EMPTY);
        }
    }
}

// ---------- Actors ----------

fn actor_box(g: &Game, a: &ActorState) -> (i32, i32) {
    let k = &g.actor_kinds[usize::from(a.kind)];
    (i32::from(k.w), i32::from(k.h))
}

fn actor_solid(g: &Game, s: &State, x: i32, y: i32, w: i32, h: i32) -> bool {
    let (c0, c1, r0, r1) = cells_of(x, y, w, h);
    (r0..=r1).any(|r| (c0..=c1).any(|c| kind_at(g, s, c, r).block == Block::Solid))
}

/// Whether an actor's box at x is outside the room or in a wall.
fn blocked_x(g: &Game, s: &State, i: usize, nx: i32) -> bool {
    let a = &s.actors[i];
    let (w, h) = actor_box(g, a);
    nx < 0 || nx + w > PIX_W || actor_solid(g, s, nx, a.y, w, h)
}

fn blocked_y(g: &Game, s: &State, i: usize, ny: i32) -> bool {
    let a = &s.actors[i];
    let (w, h) = actor_box(g, a);
    ny < 0 || ny + h > PIX_H || actor_solid(g, s, a.x, ny, w, h)
}

/// Whether there is something to stand on under the leading edge of an actor's box moved to x (going `d` along).
fn floor_at(g: &Game, s: &State, i: usize, nx: i32, d: i32) -> bool {
    let a = &s.actors[i];
    let (w, h) = actor_box(g, a);
    let ahead = if d > 0 { nx + w - 1 } else { nx };
    kind_at(g, s, ahead.div_euclid(CELL), (a.y + h).div_euclid(CELL)).block != Block::None
}

/// The player's box overlapping an actor's.
fn overlaps_player(g: &Game, s: &State, a: &ActorState) -> bool {
    touches(s, g, a)
}

/// Moves the player one pixel sideways for a lift, if it is free: not out of the room, not into a wall.
fn shove_x(g: &Game, s: &mut State, d: i32) -> bool {
    let nx = s.x + d;
    if nx < 0 || nx + PLAYER_W > PIX_W || hits_solid(g, s, nx, s.y) {
        return false;
    }
    s.x = nx;
    true
}

fn shove_y(g: &Game, s: &mut State, d: i32) -> bool {
    let ny = s.y + d;
    if ny < 0 || ny + PLAYER_H > PIX_H || hits_solid(g, s, s.x, ny) {
        return false;
    }
    s.y = ny;
    true
}

/// Moves an actor one pixel along one axis. A lift (GAMEKIT-RULES.md section 10) takes the player along if it is
/// standing on it (a wall in the way leaves it behind sideways; up or down it is crushed), and pushes a player it moves
/// into (crushed if there is no room).
fn shift_actor(g: &Game, s: &mut State, i: usize, dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    let a = &s.actors[i];
    let k = &g.actor_kinds[usize::from(a.kind)];
    if !k.lift {
        s.actors[i].x += dx;
        s.actors[i].y += dy;
        return;
    }
    let w = i32::from(k.w);
    let riding = s.mode == Mode::Ground && s.y + PLAYER_H == a.y && s.x < a.x + w && a.x < s.x + PLAYER_W;
    let was_in = overlaps_player(g, s, a);
    s.actors[i].x += dx;
    s.actors[i].y += dy;
    if riding {
        if dx != 0 {
            shove_x(g, s, dx);
        } else if !shove_y(g, s, dy) {
            s.pending_death = true;
        }
    } else if !was_in && overlaps_player(g, s, &s.actors[i]) {
        let moved = if dx != 0 { shove_x(g, s, dx) } else { shove_y(g, s, dy) };
        if !moved {
            s.pending_death = true;
        }
    }
}

/// One pixel sideways for an actor: false (and no move) when a wall or the room's edge is in the way, or, walking,
/// when there's nothing to stand on under the leading edge.
fn actor_step_x(g: &Game, s: &mut State, i: usize, d: i32, floor: bool) -> bool {
    let nx = s.actors[i].x + d;
    if blocked_x(g, s, i, nx) || (floor && !floor_at(g, s, i, nx, d)) {
        return false;
    }
    shift_actor(g, s, i, d, 0);
    true
}

fn actor_step_y(g: &Game, s: &mut State, i: usize, d: i32) -> bool {
    let ny = s.actors[i].y + d;
    if blocked_y(g, s, i, ny) {
        return false;
    }
    shift_actor(g, s, i, 0, d);
    true
}

/// The `move` and `walk` actions (GAMEKIT-RULES.md section 10): `by` pixels, one at a time.
fn move_actor(g: &Game, s: &mut State, i: usize, by: u8, heading: Heading, floor: bool) {
    for _ in 0..by {
        let a = s.actors[i].clone();
        match heading {
            Heading::Between => {
                let (tx, ty) = if a.dir >= 0 { (a.x2, a.y2) } else { (a.x1, a.y1) };
                shift_actor(g, s, i, (tx - a.x).signum(), 0);
                shift_actor(g, s, i, 0, (ty - a.y).signum());
                if s.actors[i].x == tx && s.actors[i].y == ty {
                    s.actors[i].dir = -a.dir;
                    break;
                }
            }
            Heading::Forward => {
                if !actor_step_x(g, s, i, i32::from(a.face), floor) {
                    s.actors[i].face = -a.face;
                    break;
                }
            }
            Heading::Towards | Heading::Away => {
                let sign = if heading == Heading::Towards { 1 } else { -1 };
                let dx = sign * (s.x - a.x).signum();
                let dy = sign * (s.y - a.y).signum();
                if dx != 0 {
                    s.actors[i].face = dx as i8;
                }
                if floor {
                    if dx == 0 || !actor_step_x(g, s, i, dx, true) {
                        break;
                    }
                } else {
                    let mut moved = false;
                    if dx != 0 {
                        moved |= actor_step_x(g, s, i, dx, false);
                    }
                    if dy != 0 {
                        moved |= actor_step_y(g, s, i, dy);
                    }
                    if !moved {
                        break;
                    }
                }
            }
            Heading::Left | Heading::Right => {
                let d = if heading == Heading::Left { -1 } else { 1 };
                s.actors[i].face = d as i8;
                if !actor_step_x(g, s, i, d, floor) {
                    break;
                }
            }
            Heading::Up | Heading::Down => {
                if !actor_step_y(g, s, i, if heading == Heading::Up { -1 } else { 1 }) {
                    break;
                }
            }
        }
    }
}

/// The actors' own rules, once a tick (step 5): for each live actor, in order, every `every` rule of its kind whose
/// time it is, in the table's order.
fn move_actors(g: &Game, s: &mut State) {
    let program = std::sync::Arc::clone(&s.program);
    for i in 0..s.actors.len() {
        let kind = s.actors[i].kind;
        for e in &program.rules {
            if !s.actors[i].alive {
                break;
            }
            if e.scope == SCOPE_ACTOR && e.scope_id == kind && e.event == EV_EVERY && e.arg_b > 0 && s.tick.is_multiple_of(u32::from(e.arg_b)) {
                run_code(g, s, &program, usize::from(e.code), Ctx::Actor(i, kind));
            }
        }
    }
}

fn touches(s: &State, g: &Game, a: &ActorState) -> bool {
    let (w, h) = actor_box(g, a);
    s.x < a.x + w && a.x < s.x + PLAYER_W && s.y < a.y + h && a.y < s.y + PLAYER_H
}

// ---------- Rooms ----------

fn enter_room(g: &Game, s: &mut State, room: usize, place: Option<(i32, i32)>) {
    let r = &g.rooms[room];
    s.room = room;
    s.cells = r.cells.clone();
    s.crumbling.clear();
    s.actors = r.actors.iter().map(|a| ActorState { kind: a.kind, x: i32::from(a.x), y: i32::from(a.y), x1: i32::from(a.x), y1: i32::from(a.y), x2: i32::from(a.x2), y2: i32::from(a.y2), dir: 1, face: if a.x2 < a.x { -1 } else { 1 }, alive: true }).collect();
    s.exit_open = false;
    s.pickups_left = s.cells.iter().filter(|k| g.kinds[usize::from(**k)].pickup).count() as u16;
    let (x, y) = place.unwrap_or((i32::from(r.start.0), i32::from(r.start.1)));
    s.x = x;
    s.y = y;
    s.mode = Mode::Ground;
    s.jump_i = 0;
    s.air_dir = 0;
    s.slide = 0;
    s.exit_side = None;
    s.queue.clear();
    s.raise(What::Event(Event::RoomEntered), Ctx::None);
    if s.pickups_left == 0 {
        s.raise(What::Event(Event::AllPickupsCollected), Ctx::None);
    }
    drain(g, s);
}

// ---------- Rules ----------

fn random(s: &mut State) -> u8 {
    let mut x = s.rng;
    x ^= x << 7;
    x ^= x >> 9;
    x ^= x << 8;
    s.rng = x;
    (x >> 8) as u8
}

fn matches(e: &RuleEntry, r: &Raised, tick: u32) -> bool {
    match r.what {
        What::Tick => e.event == EV_EVERY && e.arg_b > 0 && tick.is_multiple_of(u32::from(e.arg_b)),
        What::Event(ev) => {
            let (code, a, b) = event_code(ev);
            code != EV_EVERY && code == e.event && a == e.arg_a && b == e.arg_b
        }
        What::Cross { var, old, new } => {
            let v = i32::from(e.arg_b);
            (e.event == EV_VAR_AT_LEAST && e.arg_a == var && old < v && v <= new) || (e.event == EV_VAR_AT_MOST && e.arg_a == var && old > v && v >= new)
        }
    }
}

fn dispatch(g: &Game, s: &mut State, r: Raised) {
    // An event about a cell or an actor that has since changed or gone is dropped.
    match r.ctx {
        Ctx::Cell(i, k) if s.cells[i] != k => return,
        Ctx::Actor(i, _) if !s.actors[i].alive => return,
        _ => {}
    }
    // The rule table is in order: the game's rules, the rooms', the tile kinds', the actor kinds'.
    let program = std::sync::Arc::clone(&s.program);
    if s.log
        && let What::Event(ev) = r.what
    {
        s.logged.push(Logged::Event(ev));
    }
    // A counter crossing a line is noted only when a rule answered it.
    let mut announced = false;
    for (n, e) in program.rules.iter().enumerate() {
        let here = match e.scope {
            SCOPE_GAME => true,
            SCOPE_ROOM => usize::from(e.scope_id) == s.room,
            SCOPE_TILE => matches!(r.ctx, Ctx::Cell(_, k) if k == e.scope_id),
            SCOPE_ACTOR => matches!(r.ctx, Ctx::Actor(_, k) if k == e.scope_id),
            _ => false,
        };
        if here && matches(e, &r, s.tick) {
            if s.log {
                if let (What::Cross { var, old, new }, false) = (r.what, announced) {
                    s.logged.push(Logged::Crossed { var, old, new });
                    announced = true;
                }
                s.logged.push(Logged::Rule(n));
            }
            run_code(g, s, &program, usize::from(e.code), r.ctx);
        }
    }
}

fn set_ability(s: &mut State, a: Ability, value: i32) {
    s.abilities[a.index()] = value;
}

/// The bytecode interpreter (GAMEKIT-BYTECODE.md): runs one rule's code from `pc` to its END, or to a failed REQ.
fn run_code(g: &Game, s: &mut State, program: &Program, mut pc: usize, ctx: Ctx) {
    let code = &program.code;
    let mut stack: Vec<u16> = Vec::with_capacity(MAX_STACK);
    macro_rules! pop {
        () => {
            stack.pop().unwrap_or(0)
        };
    }
    loop {
        let Some(&opcode) = code.get(pc) else { return };
        let at = |i: usize| code.get(i).copied().unwrap_or(0);
        pc += 1;
        match opcode {
            op::END => return,
            op::PUSH8 => {
                stack.push(u16::from(at(pc)));
                pc += 1;
            }
            op::PUSH16 => {
                stack.push(u16::from_le_bytes([at(pc), at(pc + 1)]));
                pc += 2;
            }
            op::VAR => {
                stack.push(s.vars.get(usize::from(at(pc))).copied().unwrap_or(0).clamp(0, 65535) as u16);
                pc += 1;
            }
            op::ABIL => {
                stack.push(s.abilities.get(usize::from(at(pc))).copied().unwrap_or(0).clamp(0, 65535) as u16);
                pc += 1;
            }
            op::ROOM => stack.push(s.room as u16),
            op::PSTATE => stack.push(u16::from(s.pstate)),
            op::EXIT => stack.push(u16::from(s.exit_open)),
            op::RND => {
                let r = random(s);
                stack.push(u16::from(r));
            }
            op::BLOCKED | op::NOFLOOR | op::NEAR | op::LEVEL => {
                let mut yes = false;
                if opcode == op::NEAR {
                    let n = i32::from(at(pc));
                    pc += 1;
                    if let Ctx::Actor(i, _) = ctx {
                        let a = &s.actors[i];
                        yes = (s.x - a.x).abs() <= n && (s.y - a.y).abs() <= n;
                    }
                } else if let Ctx::Actor(i, _) = ctx {
                    let a = &s.actors[i];
                    let d = i32::from(a.face);
                    yes = match opcode {
                        op::BLOCKED => blocked_x(g, s, i, a.x + d),
                        op::NOFLOOR => !floor_at(g, s, i, a.x + d, d),
                        _ => {
                            let (_, h) = actor_box(g, a);
                            s.y < a.y + h && a.y < s.y + PLAYER_H
                        }
                    };
                }
                stack.push(u16::from(yes));
            }
            op::MOVE => {
                let (by, mode) = (at(pc), at(pc + 1));
                pc += 2;
                if let (Ctx::Actor(i, _), Some(heading)) = (ctx, Heading::ALL.get(usize::from(mode & 7))) {
                    move_actor(g, s, i, by, *heading, mode & 8 != 0);
                }
            }
            op::TURN => {
                if let Ctx::Actor(i, _) = ctx {
                    s.actors[i].face = -s.actors[i].face;
                }
            }
            op::FACE => {
                if let Ctx::Actor(i, _) = ctx {
                    let d = (s.x - s.actors[i].x).signum();
                    if d != 0 {
                        s.actors[i].face = d as i8;
                    }
                }
            }
            op::EQ | op::NE | op::LT | op::LE | op::GT | op::GE => {
                let (b, a) = (pop!(), pop!());
                let yes = match opcode {
                    op::EQ => a == b,
                    op::NE => a != b,
                    op::LT => a < b,
                    op::LE => a <= b,
                    op::GT => a > b,
                    _ => a >= b,
                };
                stack.push(u16::from(yes));
            }
            op::ADD => {
                let (b, a) = (pop!(), pop!());
                stack.push(a.saturating_add(b));
            }
            op::SUB => {
                let (b, a) = (pop!(), pop!());
                stack.push(a.saturating_sub(b));
            }
            op::REQ => {
                if pop!() == 0 {
                    return;
                }
            }
            op::SETV => {
                let x = pop!();
                set_var(g, s, at(pc), i32::from(x));
                pc += 1;
            }
            op::SETA => {
                let x = pop!();
                if let Some(a) = ABILITIES.get(usize::from(at(pc))) {
                    set_ability(s, *a, i32::from(x));
                }
                pc += 1;
            }
            op::TIMEDA => {
                let (ticks, x) = (pop!(), pop!());
                let slot = usize::from(at(pc));
                pc += 1;
                let Some(&ability) = ABILITIES.get(slot) else { continue };
                if let Some(t) = s.timed.iter_mut().find(|t| t.ability == ability) {
                    t.ticks = ticks;
                } else if s.timed.len() < MAX_TIMED {
                    let old = s.ability(ability);
                    s.timed.push(TimedAbility { ability, old, ticks });
                } else {
                    continue;
                }
                set_ability(s, ability, i32::from(x));
            }
            op::STATE => {
                let i = at(pc);
                if let Some(st) = program.states.get(usize::from(i)) {
                    s.pstate = i;
                    for (a, v) in st {
                        if let Some(a) = ABILITIES.get(usize::from(*a)) {
                            set_ability(s, *a, i32::from(*v));
                        }
                    }
                }
                pc += 1;
            }
            op::EXITOPEN => s.exit_open = true,
            op::EXITSHUT => s.exit_open = false,
            op::DOORS => {
                for idx in 0..s.cells.len() {
                    if g.kinds[usize::from(s.cells[idx])].door {
                        set_cell(g, s, idx, K_EMPTY);
                    }
                }
            }
            op::TILE => {
                if let Ctx::Cell(i, _) = ctx {
                    set_cell(g, s, i, at(pc));
                }
                pc += 1;
            }
            op::TILEAT => {
                let (col, row) = (usize::from(at(pc)), usize::from(at(pc + 1)));
                if col < ROOM_W && row < ROOM_H {
                    set_cell(g, s, row * ROOM_W + col, at(pc + 2));
                }
                pc += 3;
            }
            op::COLLECT => {
                if let Ctx::Cell(i, _) = ctx {
                    set_cell(g, s, i, K_EMPTY);
                }
            }
            op::REMOVE => {
                if let Ctx::Actor(i, _) = ctx {
                    s.actors[i].alive = false;
                }
            }
            op::ACTOR => {
                let (y, x) = (pop!() as i16, pop!() as i16);
                let kind = at(pc);
                pc += 1;
                if usize::from(kind) < g.actor_kinds.len() && s.actors.len() < MAX_ACTORS {
                    let (x, y) = (i32::from(x), i32::from(y));
                    s.actors.push(ActorState { kind, x, y, x1: x, y1: y, x2: x, y2: y, dir: 1, face: 1, alive: true });
                }
            }
            op::TELEPORT => {
                let (y, x) = (pop!() as i16, pop!() as i16);
                let room = usize::from(at(pc));
                pc += 1;
                if room < g.rooms.len() {
                    s.pending_teleport = Some((room, i32::from(x), i32::from(y)));
                }
            }
            op::SOUND | op::MUSIC | op::MSG => {
                let text = program.strings.get(usize::from(at(pc))).cloned().unwrap_or_default();
                s.effects.push(match opcode {
                    op::SOUND => Effect::Sound(text),
                    op::MUSIC => Effect::Music(text),
                    _ => Effect::Message(text),
                });
                pc += 1;
            }
            op::BORDER => {
                s.effects.push(Effect::Border(at(pc)));
                pc += 1;
            }
            op::TSTART => {
                let ticks = pop!();
                if let Some(t) = s.timers.get_mut(usize::from(at(pc))) {
                    *t = ticks;
                }
                pc += 1;
            }
            op::TSTOP => {
                if let Some(t) = s.timers.get_mut(usize::from(at(pc))) {
                    *t = 0;
                }
                pc += 1;
            }
            op::DIE => s.pending_death = true,
            op::DONE => s.pending_complete = true,
            op::WIN => s.pending_win = true,
            op::LOSE => s.pending_lose = true,
            _ => return,
        }
    }
}

fn drain(g: &Game, s: &mut State) {
    let mut handled = 0;
    while !s.queue.is_empty() && handled < MAX_EVENTS {
        let r = s.queue.remove(0);
        handled += 1;
        dispatch(g, s, r);
    }
    s.queue.clear();
}

// ---------- A tick ----------

fn outcomes(g: &Game, s: &mut State) {
    for _ in 0..4 {
        if s.pending_win {
            s.pending_win = false;
            s.phase = Phase::Won;
        }
        if s.pending_lose {
            s.pending_lose = false;
            s.phase = Phase::GameOver;
        }
        if s.phase != Phase::Playing {
            s.pending_death = false;
            s.pending_complete = false;
            s.pending_teleport = None;
            return;
        }
        if s.pending_death {
            s.pending_death = false;
            s.pending_complete = false;
            s.pending_teleport = None;
            let lives = s.vars[usize::from(VAR_LIVES)];
            s.phase = Phase::Dying(DYING_TICKS);
            set_var(g, s, VAR_LIVES, lives - 1);
            s.raise(What::Event(Event::Died), Ctx::None);
            drain(g, s);
        } else if s.pending_complete {
            s.pending_complete = false;
            s.raise(What::Event(Event::RoomComplete), Ctx::None);
            drain(g, s);
            match g.rooms[s.room].next {
                Some(r) => enter_room(g, s, usize::from(r), None),
                None => s.phase = Phase::Won,
            }
        } else if let Some((room, x, y)) = s.pending_teleport.take() {
            enter_room(g, s, room, Some((x, y)));
        } else {
            return;
        }
    }
}

fn finish_death(g: &Game, s: &mut State) {
    if s.vars[usize::from(VAR_LIVES)] <= 0 {
        s.phase = Phase::GameOver;
        return;
    }
    s.phase = Phase::Playing;
    s.abilities = base_abilities(g);
    s.timed.clear();
    s.pstate = 0;
    let room = s.room;
    enter_room(g, s, room, None);
    outcomes(g, s);
}

/// One tick, 1/50 s.
pub fn step(g: &Game, s: &mut State, input: u8) {
    s.effects.clear();
    if input & RESTART != 0 && matches!(s.phase, Phase::Playing | Phase::Dying(_)) {
        s.tick += 1;
        s.phase = Phase::Playing;
        s.abilities = base_abilities(g);
        s.timed.clear();
        s.pstate = 0;
        let room = s.room;
        enter_room(g, s, room, None);
        outcomes(g, s);
        s.prev_input = input;
        return;
    }
    match s.phase {
        Phase::GameOver | Phase::Won => return,
        Phase::Dying(n) => {
            s.tick += 1;
            if n <= 1 {
                finish_death(g, s);
            } else {
                s.phase = Phase::Dying(n - 1);
            }
            return;
        }
        Phase::Playing => {}
    }
    s.tick += 1;
    // 1 Timers, timed abilities, then the tick's own rules.
    for t in 0..MAX_TIMERS {
        if s.timers[t] > 0 {
            s.timers[t] -= 1;
            if s.timers[t] == 0 {
                s.raise(What::Event(Event::TimerExpired(t as u8)), Ctx::None);
            }
        }
    }
    let mut i = 0;
    while i < s.timed.len() {
        s.timed[i].ticks = s.timed[i].ticks.saturating_sub(1);
        if s.timed[i].ticks == 0 {
            let t = s.timed.remove(i);
            set_ability(s, t.ability, t.old);
        } else {
            i += 1;
        }
    }
    s.raise(What::Tick, Ctx::None);
    drain(g, s);
    // 2 The player.
    player(g, s, input);
    // 3 Leaving by an edge.
    if let Some(side) = s.exit_side.take() {
        let target = usize::from(g.rooms[s.room].exits[side].unwrap_or(0));
        let (x, y) = match side {
            0 => (PIX_W - PLAYER_W, s.y),
            1 => (0, s.y),
            2 => (s.x, PIX_H - PLAYER_H),
            _ => (s.x, 0),
        };
        enter_room(g, s, target, Some((x, y)));
    }
    // 4 What the player's box is touching: cells in reading order.
    let (c0, c1, r0, r1) = cells_of(s.x, s.y, PLAYER_W, PLAYER_H);
    for r in r0.max(0)..=r1.min(ROOM_H as i32 - 1) {
        for c in c0.max(0)..=c1.min(ROOM_W as i32 - 1) {
            let idx = r as usize * ROOM_W + c as usize;
            let k = s.cells[idx];
            if s.program.tile_listens(k) {
                s.raise(What::Event(Event::TileTouched), Ctx::Cell(idx, k));
            }
        }
    }
    // 5 The actors move, then touch.
    move_actors(g, s);
    for i in 0..s.actors.len() {
        let a = &s.actors[i];
        if a.alive && touches(s, g, a) {
            let k = a.kind;
            s.raise(What::Event(Event::ActorTouched), Ctx::Actor(i, k));
        }
    }
    // 6 Everything raised, in order; then what it led to.
    drain(g, s);
    outcomes(g, s);
    s.prev_input = input;
}

/// Plays a recorded run of inputs from the start; the state it ends in.
#[allow(dead_code)]
pub fn replay(g: &Game, inputs: &[u8]) -> State {
    let mut s = State::new(g);
    for i in inputs {
        step(g, &mut s, *i);
    }
    s
}

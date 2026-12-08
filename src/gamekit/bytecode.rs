//! The rules as bytecode: what every machine's interpreter runs. GAMEKIT-BYTECODE.md specifies it exactly; the
//! reference interpreter is in `sim.rs` (`run_code`), and the Z80 and 6502 ones are written from the document.
//!
//! A program is a table of rules (each with the event it answers) and the code they run. A rule's code is its
//! conditions (each ending in `REQ`, which stops the rule if false) then its actions, then `END`. Values are
//! unsigned 16-bit words on a stack of at most four.

use super::game::Game;
use super::rules::*;
use crate::i18n::tf;

/// The most rules in a game.
pub const MAX_RULES: usize = 64;
/// The most bytes of code.
pub const MAX_CODE: usize = 4096;
/// The most strings (sound, music and message names).
pub const MAX_STRINGS: usize = 48;
/// The longest string, in bytes.
pub const MAX_STRING: usize = 60;
/// The deepest the stack gets.
pub const MAX_STACK: usize = 4;

pub mod op {
    pub const END: u8 = 0x00;
    pub const PUSH8: u8 = 0x01;
    pub const PUSH16: u8 = 0x02;
    pub const VAR: u8 = 0x03;
    pub const ABIL: u8 = 0x04;
    pub const ROOM: u8 = 0x05;
    pub const PSTATE: u8 = 0x06;
    pub const EXIT: u8 = 0x07;
    pub const RND: u8 = 0x08;
    pub const BLOCKED: u8 = 0x09;
    pub const NOFLOOR: u8 = 0x0A;
    pub const NEAR: u8 = 0x0B;
    pub const LEVEL: u8 = 0x0C;
    pub const EQ: u8 = 0x10;
    pub const NE: u8 = 0x11;
    pub const LT: u8 = 0x12;
    pub const LE: u8 = 0x13;
    pub const GT: u8 = 0x14;
    pub const GE: u8 = 0x15;
    pub const ADD: u8 = 0x18;
    pub const SUB: u8 = 0x19;
    pub const REQ: u8 = 0x20;
    pub const SETV: u8 = 0x30;
    pub const SETA: u8 = 0x31;
    pub const TIMEDA: u8 = 0x32;
    pub const STATE: u8 = 0x33;
    pub const EXITOPEN: u8 = 0x34;
    pub const EXITSHUT: u8 = 0x35;
    pub const DOORS: u8 = 0x36;
    pub const TILE: u8 = 0x37;
    pub const TILEAT: u8 = 0x38;
    pub const COLLECT: u8 = 0x39;
    pub const REMOVE: u8 = 0x3A;
    pub const ACTOR: u8 = 0x3B;
    pub const TELEPORT: u8 = 0x3C;
    pub const MOVE: u8 = 0x3D;
    pub const TURN: u8 = 0x3E;
    pub const FACE: u8 = 0x3F;
    pub const SOUND: u8 = 0x40;
    pub const MUSIC: u8 = 0x41;
    pub const MSG: u8 = 0x42;
    pub const BORDER: u8 = 0x43;
    pub const TSTART: u8 = 0x44;
    pub const TSTOP: u8 = 0x45;
    pub const DIE: u8 = 0x50;
    pub const DONE: u8 = 0x51;
    pub const WIN: u8 = 0x52;
    pub const LOSE: u8 = 0x53;
}

/// Each opcode: its number, name, the bytes of operand after it, how many words it pops and pushes, and its cost
/// class (1 a few instructions; 2 a short loop or a table; 3 touches many cells or actors).
pub const OPS: [(u8, &str, usize, usize, usize, u8); 48] = [
    (op::END, "END", 0, 0, 0, 1),
    (op::PUSH8, "PUSH8", 1, 0, 1, 1),
    (op::PUSH16, "PUSH16", 2, 0, 1, 1),
    (op::VAR, "VAR", 1, 0, 1, 1),
    (op::ABIL, "ABIL", 1, 0, 1, 1),
    (op::ROOM, "ROOM", 0, 0, 1, 1),
    (op::PSTATE, "PSTATE", 0, 0, 1, 1),
    (op::EXIT, "EXIT", 0, 0, 1, 1),
    (op::RND, "RND", 0, 0, 1, 1),
    (op::BLOCKED, "BLOCKED", 0, 0, 1, 2),
    (op::NOFLOOR, "NOFLOOR", 0, 0, 1, 2),
    (op::NEAR, "NEAR", 1, 0, 1, 1),
    (op::LEVEL, "LEVEL", 0, 0, 1, 1),
    (op::EQ, "EQ", 0, 2, 1, 1),
    (op::NE, "NE", 0, 2, 1, 1),
    (op::LT, "LT", 0, 2, 1, 1),
    (op::LE, "LE", 0, 2, 1, 1),
    (op::GT, "GT", 0, 2, 1, 1),
    (op::GE, "GE", 0, 2, 1, 1),
    (op::ADD, "ADD", 0, 2, 1, 1),
    (op::SUB, "SUB", 0, 2, 1, 1),
    (op::REQ, "REQ", 0, 1, 0, 1),
    (op::SETV, "SETV", 1, 1, 0, 2),
    (op::SETA, "SETA", 1, 1, 0, 1),
    (op::TIMEDA, "TIMEDA", 1, 2, 0, 2),
    (op::STATE, "STATE", 1, 0, 0, 2),
    (op::EXITOPEN, "EXITOPEN", 0, 0, 0, 1),
    (op::EXITSHUT, "EXITSHUT", 0, 0, 0, 1),
    (op::DOORS, "DOORS", 0, 0, 0, 3),
    (op::TILE, "TILE", 1, 0, 0, 2),
    (op::TILEAT, "TILEAT", 3, 0, 0, 2),
    (op::COLLECT, "COLLECT", 0, 0, 0, 2),
    (op::REMOVE, "REMOVE", 0, 0, 0, 1),
    (op::ACTOR, "ACTOR", 1, 2, 0, 2),
    (op::TELEPORT, "TELEPORT", 1, 2, 0, 1),
    (op::MOVE, "MOVE", 2, 0, 0, 3),
    (op::TURN, "TURN", 0, 0, 0, 1),
    (op::FACE, "FACE", 0, 0, 0, 1),
    (op::SOUND, "SOUND", 1, 0, 0, 1),
    (op::MUSIC, "MUSIC", 1, 0, 0, 1),
    (op::MSG, "MSG", 1, 0, 0, 1),
    (op::BORDER, "BORDER", 1, 0, 0, 1),
    (op::TSTART, "TSTART", 1, 1, 0, 1),
    (op::TSTOP, "TSTOP", 1, 0, 0, 1),
    (op::DIE, "DIE", 0, 0, 0, 1),
    (op::DONE, "DONE", 0, 0, 0, 1),
    (op::WIN, "WIN", 0, 0, 0, 1),
    (op::LOSE, "LOSE", 0, 0, 0, 1),
];

/// Where a rule belongs: its scope.
pub const SCOPE_GAME: u8 = 0;
pub const SCOPE_ROOM: u8 = 1;
pub const SCOPE_TILE: u8 = 2;
pub const SCOPE_ACTOR: u8 = 3;

/// An event's number in the rule table.
pub const EV_GAME_START: u8 = 0;
pub const EV_ROOM_ENTERED: u8 = 1;
pub const EV_ROOM_COMPLETE: u8 = 2;
pub const EV_EVERY: u8 = 3;
pub const EV_VAR_AT_LEAST: u8 = 4;
pub const EV_VAR_AT_MOST: u8 = 5;
pub const EV_TILE_TOUCHED: u8 = 6;
pub const EV_ACTOR_TOUCHED: u8 = 7;
pub const EV_ALL_PICKUPS: u8 = 8;
pub const EV_LANDED: u8 = 9;
pub const EV_FELL_TOO_FAR: u8 = 10;
pub const EV_JUMPED: u8 = 11;
pub const EV_DIED: u8 = 12;
pub const EV_TIMER: u8 = 13;

/// An event as (number, byte argument, word argument).
pub fn event_code(e: Event) -> (u8, u8, u16) {
    match e {
        Event::GameStart => (EV_GAME_START, 0, 0),
        Event::RoomEntered => (EV_ROOM_ENTERED, 0, 0),
        Event::RoomComplete => (EV_ROOM_COMPLETE, 0, 0),
        Event::Every(n) => (EV_EVERY, 0, n),
        Event::VarAtLeast { var, value } => (EV_VAR_AT_LEAST, var, value as u16),
        Event::VarAtMost { var, value } => (EV_VAR_AT_MOST, var, value as u16),
        Event::TileTouched => (EV_TILE_TOUCHED, 0, 0),
        Event::ActorTouched => (EV_ACTOR_TOUCHED, 0, 0),
        Event::AllPickupsCollected => (EV_ALL_PICKUPS, 0, 0),
        Event::Landed => (EV_LANDED, 0, 0),
        Event::FellTooFar => (EV_FELL_TOO_FAR, 0, 0),
        Event::Jumped => (EV_JUMPED, 0, 0),
        Event::Died => (EV_DIED, 0, 0),
        Event::TimerExpired(t) => (EV_TIMER, t, 0),
    }
}

/// One row of the rule table (8 bytes when written out: scope, scope number, event, byte argument, word argument
/// low and high, code offset low and high).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleEntry {
    pub scope: u8,
    pub scope_id: u8,
    pub event: u8,
    pub arg_a: u8,
    pub arg_b: u16,
    pub code: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub rules: Vec<RuleEntry>,
    pub code: Vec<u8>,
    pub strings: Vec<String>,
    /// For each player state: the abilities it sets (ability number, value).
    pub states: Vec<Vec<(u8, u16)>>,
}

impl Program {
    /// Whether tile kind `k` has a rule on being touched (the simulator raises the event only for those).
    pub fn tile_listens(&self, k: u8) -> bool {
        self.rules.iter().any(|r| r.scope == SCOPE_TILE && r.scope_id == k && r.event == EV_TILE_TOUCHED)
    }

    #[allow(dead_code)] // the Z80 and 6502 interpreters' input; tested
    /// The program as bytes: a count, the rule table, the code length and code, the strings, the states.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![self.rules.len() as u8];
        for r in &self.rules {
            out.extend([r.scope, r.scope_id, r.event, r.arg_a]);
            out.extend(r.arg_b.to_le_bytes());
            out.extend(r.code.to_le_bytes());
        }
        out.extend((self.code.len() as u16).to_le_bytes());
        out.extend(&self.code);
        out.push(self.strings.len() as u8);
        for s in &self.strings {
            out.push(s.len() as u8);
            out.extend(s.as_bytes());
        }
        out.push(self.states.len() as u8);
        for st in &self.states {
            out.push(st.len() as u8);
            for (a, v) in st {
                out.push(*a);
                out.extend(v.to_le_bytes());
            }
        }
        out
    }

    /// The code as lines of text: the rule table and each rule's instructions.
    pub fn listing(&self) -> String {
        let mut out = String::new();
        for (n, r) in self.rules.iter().enumerate() {
            out.push_str(&format!("rule {n}: scope {} {} event {} a={} b={} code @{}\n", r.scope, r.scope_id, r.event, r.arg_a, r.arg_b, r.code));
            let mut pc = usize::from(r.code);
            while let Some(&byte) = self.code.get(pc) {
                let Some(info) = OPS.iter().find(|o| o.0 == byte) else {
                    out.push_str(&format!("  {pc:04}  ?{byte:02X}\n"));
                    break;
                };
                let operands = &self.code[pc + 1..(pc + 1 + info.2).min(self.code.len())];
                let shown: Vec<String> = if byte == op::PUSH16 && operands.len() == 2 { vec![u16::from_le_bytes([operands[0], operands[1]]).to_string()] } else { operands.iter().map(u8::to_string).collect() };
                out.push_str(format!("  {pc:04}  {} {}", info.1, shown.join(" ")).trim_end());
                out.push('\n');
                pc += 1 + info.2;
                if byte == op::END {
                    break;
                }
            }
        }
        out
    }
}

struct Compiler<'a> {
    g: &'a Game,
    p: Program,
    errors: Vec<String>,
    /// What rule is being compiled, for messages.
    at: String,
    depth: usize,
}

impl Compiler<'_> {
    fn fail(&mut self, message: String) {
        self.errors.push(format!("{}: {message}", self.at));
    }
    fn byte(&mut self, b: u8) {
        self.p.code.push(b);
    }
    fn push(&mut self, v: u16) {
        self.depth += 1;
        if self.depth > MAX_STACK {
            self.fail(crate::i18n::tr("This rule is too tangled for the machines' stack.").to_string());
        }
        if v <= 255 {
            self.byte(op::PUSH8);
            self.byte(v as u8);
        } else {
            self.byte(op::PUSH16);
            self.p.code.extend(v.to_le_bytes());
        }
    }
    /// A number in a rule, made a word: out of range numbers are an error.
    fn word(&mut self, v: i32, clamp_low: bool) -> u16 {
        if v < 0 && clamp_low {
            return 0;
        }
        match u16::try_from(v) {
            Ok(w) => w,
            Err(_) => {
                self.fail(tf!("The number {v} doesn't fit: numbers here go from 0 to 65535."));
                0
            }
        }
    }
    fn var(&mut self, v: VarId) -> u8 {
        if usize::from(v) >= self.g.counters.len() {
            self.fail(tf!("A rule uses counter number {v}, which the game doesn't have."));
        }
        v
    }
    fn string(&mut self, s: &str) -> u8 {
        if s.len() > MAX_STRING {
            self.fail(tf!("The text \"{s}\" is longer than {MAX_STRING} letters."));
            return 0;
        }
        if let Some(i) = self.p.strings.iter().position(|x| x == s) {
            return i as u8;
        }
        if self.p.strings.len() >= MAX_STRINGS {
            self.fail(tf!("A game can have {MAX_STRINGS} different sound, music and message names."));
            return 0;
        }
        self.p.strings.push(s.to_string());
        (self.p.strings.len() - 1) as u8
    }
    fn limit(&mut self, n: usize, most: usize, what: &str) -> u8 {
        if n > most {
            self.fail(tf!("A rule uses {what} number {}, but there are only {}.", n + 1, most + 1));
            return 0;
        }
        n as u8
    }

    fn cond(&mut self, c: &Cond) {
        self.depth = 0;
        match *c {
            Cond::Var { var, cmp, value } => {
                let v = self.var(var);
                if value < 0 {
                    // A variable is never below 0: the answer is known.
                    let yes = matches!(cmp, Cmp::Ne | Cmp::Gt | Cmp::Ge);
                    self.push(u16::from(yes));
                } else {
                    self.byte(op::VAR);
                    self.byte(v);
                    self.depth = 1;
                    let w = self.word(value, false);
                    self.push(w);
                    self.byte(match cmp {
                        Cmp::Eq => op::EQ,
                        Cmp::Ne => op::NE,
                        Cmp::Lt => op::LT,
                        Cmp::Le => op::LE,
                        Cmp::Gt => op::GT,
                        Cmp::Ge => op::GE,
                    });
                }
            }
            Cond::AbilityOn(a) => {
                self.byte(op::ABIL);
                self.byte(a.index() as u8);
            }
            Cond::AbilityOff(a) => {
                self.byte(op::ABIL);
                self.byte(a.index() as u8);
                self.depth = 1;
                self.push(0);
                self.byte(op::EQ);
            }
            Cond::InRoom(r) => {
                self.byte(op::ROOM);
                self.depth = 1;
                self.push(r);
                self.byte(op::EQ);
            }
            Cond::Chance(n) => {
                self.byte(op::RND);
                self.depth = 1;
                self.push(u16::from(n));
                self.byte(op::LT);
            }
            Cond::ExitOpen => self.byte(op::EXIT),
            Cond::ExitClosed => {
                self.byte(op::EXIT);
                self.depth = 1;
                self.push(0);
                self.byte(op::EQ);
            }
            Cond::InState(s) => {
                self.byte(op::PSTATE);
                self.depth = 1;
                self.push(u16::from(s));
                self.byte(op::EQ);
            }
            Cond::BlockedAhead => self.byte(op::BLOCKED),
            Cond::NoFloorAhead => self.byte(op::NOFLOOR),
            Cond::PlayerWithin(n) => {
                self.byte(op::NEAR);
                self.byte(n);
            }
            Cond::PlayerLevel => self.byte(op::LEVEL),
        }
        self.byte(op::REQ);
    }

    fn action(&mut self, a: &Action) {
        self.depth = 0;
        match a {
            Action::Set { var, value } => {
                let v = self.var(*var);
                let w = self.word(*value, true);
                self.push(w);
                self.byte(op::SETV);
                self.byte(v);
            }
            Action::Add { var, by } => {
                let v = self.var(*var);
                self.byte(op::VAR);
                self.byte(v);
                self.depth = 1;
                let w = self.word(by.saturating_abs(), false);
                self.push(w);
                self.byte(if *by >= 0 { op::ADD } else { op::SUB });
                self.byte(op::SETV);
                self.byte(v);
            }
            Action::AddVar { to, from } => {
                let (t, f) = (self.var(*to), self.var(*from));
                self.byte(op::VAR);
                self.byte(t);
                self.byte(op::VAR);
                self.byte(f);
                self.byte(op::ADD);
                self.byte(op::SETV);
                self.byte(t);
            }
            Action::SetAbility { ability, value } => {
                let w = self.word(*value, true);
                self.push(w);
                self.byte(op::SETA);
                self.byte(ability.index() as u8);
            }
            Action::AbilityFor { ability, value, ticks } => {
                let w = self.word(*value, true);
                self.push(w);
                self.push(*ticks);
                self.byte(op::TIMEDA);
                self.byte(ability.index() as u8);
            }
            Action::SetState(s) => {
                self.byte(op::STATE);
                self.byte(*s);
            }
            Action::OpenExit => self.byte(op::EXITOPEN),
            Action::CloseExit => self.byte(op::EXITSHUT),
            Action::OpenDoors => self.byte(op::DOORS),
            Action::ChangeTile { at: Where::Touched, kind } => {
                self.byte(op::TILE);
                self.byte(*kind);
            }
            Action::ChangeTile { at: Where::At { col, row }, kind } => {
                self.byte(op::TILEAT);
                self.byte(*col);
                self.byte(*row);
                self.byte(*kind);
            }
            Action::Collect => self.byte(op::COLLECT),
            Action::RemoveActor => self.byte(op::REMOVE),
            Action::AddActor { kind, x, y } => {
                self.push(*x as u16);
                self.push(*y as u16);
                self.byte(op::ACTOR);
                self.byte(*kind);
            }
            Action::Teleport { room, x, y } => {
                self.push(*x as u16);
                self.push(*y as u16);
                self.byte(op::TELEPORT);
                let r = self.limit(usize::from(*room), self.g.rooms.len().saturating_sub(1), "room");
                self.byte(r);
            }
            Action::PlaySound(s) => {
                let i = self.string(s);
                self.byte(op::SOUND);
                self.byte(i);
            }
            Action::PlayMusic(s) => {
                let i = self.string(s);
                self.byte(op::MUSIC);
                self.byte(i);
            }
            Action::Message(s) => {
                let i = self.string(s);
                self.byte(op::MSG);
                self.byte(i);
            }
            Action::StartTimer { timer, ticks } => {
                self.push(*ticks);
                self.byte(op::TSTART);
                let t = self.limit(usize::from(*timer), MAX_TIMERS - 1, "timer");
                self.byte(t);
            }
            Action::StopTimer(t) => {
                self.byte(op::TSTOP);
                let t = self.limit(usize::from(*t), MAX_TIMERS - 1, "timer");
                self.byte(t);
            }
            Action::FlashBorder(c) => {
                self.byte(op::BORDER);
                self.byte(*c);
            }
            Action::LoseLife => self.byte(op::DIE),
            Action::CompleteRoom => self.byte(op::DONE),
            Action::WinGame => self.byte(op::WIN),
            Action::LoseGame => self.byte(op::LOSE),
            Action::Move { by, heading, floor } => {
                self.byte(op::MOVE);
                self.byte(*by);
                self.byte(heading.code() | (u8::from(*floor) << 3));
            }
            Action::TurnRound => self.byte(op::TURN),
            Action::FacePlayer => self.byte(op::FACE),
        }
    }

    fn rule(&mut self, scope: u8, scope_id: usize, r: &Rule, what: String) {
        self.at = what;
        if self.p.rules.len() >= MAX_RULES {
            if self.p.rules.len() == MAX_RULES {
                self.fail(tf!("A game can have {MAX_RULES} rules."));
                self.p.rules.push(RuleEntry { scope, scope_id: 0, event: 0, arg_a: 0, arg_b: 0, code: 0 });
            }
            return;
        }
        let (event, arg_a, arg_b) = event_code(r.event);
        match r.event {
            Event::VarAtLeast { var, value } | Event::VarAtMost { var, value } => {
                self.var(var);
                self.word(value, false);
            }
            Event::TimerExpired(t) => {
                self.limit(usize::from(t), MAX_TIMERS - 1, "timer");
            }
            _ => {}
        }
        let entry = RuleEntry { scope, scope_id: scope_id as u8, event, arg_a, arg_b, code: self.p.code.len() as u16 };
        for c in &r.conds {
            self.cond(c);
        }
        for a in &r.actions {
            self.action(a);
        }
        self.byte(op::END);
        if self.p.code.len() > MAX_CODE {
            self.fail(tf!("The rules need more than {MAX_CODE} bytes of code."));
        }
        self.p.rules.push(entry);
    }
}

/// Compiles the game's rules (the game's, then each room's, tile kind's and actor kind's, in that order) and its
/// player states. The errors are what stopped it: too many rules, a number that doesn't fit.
pub fn compile(g: &Game) -> Result<Program, Vec<String>> {
    let mut c = Compiler { g, p: Program::default(), errors: Vec::new(), at: String::new(), depth: 0 };
    for (n, r) in g.rules.iter().enumerate() {
        c.rule(SCOPE_GAME, 0, r, tf!("Game rule {}", n + 1));
    }
    for (i, room) in g.rooms.iter().enumerate() {
        for (n, r) in room.rules.iter().enumerate() {
            c.rule(SCOPE_ROOM, i, r, tf!("Room \"{}\", rule {}", room.name, n + 1));
        }
    }
    for (i, k) in g.kinds.iter().enumerate() {
        for (n, r) in k.rules.iter().enumerate() {
            c.rule(SCOPE_TILE, i, r, tf!("Tile \"{}\", rule {}", k.name, n + 1));
        }
    }
    for (i, k) in g.actor_kinds.iter().enumerate() {
        for (n, r) in k.rules.iter().enumerate() {
            c.rule(SCOPE_ACTOR, i, r, tf!("Actor \"{}\", rule {}", k.name, n + 1));
        }
    }
    for s in &g.states {
        let mut abilities = Vec::new();
        for (a, v) in &s.abilities {
            c.at = tf!("Player state \"{}\"", s.name);
            let w = c.word(*v, true);
            abilities.push((a.index() as u8, w));
        }
        c.p.states.push(abilities);
    }
    if c.errors.is_empty() { Ok(c.p) } else { Err(c.errors) }
}

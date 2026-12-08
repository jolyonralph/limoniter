//! The game file (`.lgame`): one machine-neutral game (rooms of tile kinds, actors, moves, rules) and its releases
//! (what each machine shows and plays). JSON with sorted, readable rooms: each room is 20 strings of 32 characters,
//! a character being a tile kind's number in `KIND_CHARS`.

use super::rules::{Ability, Action, Cmp, Cond, Event, Heading, Rule, VAR_AIR, VAR_KEYS, VAR_LIVES, VAR_SCORE, Where};
use crate::i18n::tr;
use serde::{Deserialize, Serialize};

pub const ROOM_W: usize = 32;
pub const ROOM_H: usize = 20;
pub const CELL: i32 = 8;
pub const PIX_W: i32 = 256;
pub const PIX_H: i32 = 160;
/// The player's box, in pixels (its sprite is 16 by 16, drawn 4 across from the box's left).
pub const PLAYER_W: i32 = 8;
pub const PLAYER_H: i32 = 16;
/// The most tile kinds (one character each in the file).
pub const MAX_KINDS: usize = 62;
pub const KIND_CHARS: &str = ".123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
pub const FORMAT: &str = "limoniter-game";
pub const VERSION: u32 = 1;

/// The ready-made tile kinds, in the order a new game has them.
pub const K_EMPTY: u8 = 0;
pub const K_SOLID: u8 = 1;
pub const K_PLATFORM: u8 = 2;
pub const K_LADDER: u8 = 3;
pub const K_CONVEYOR_LEFT: u8 = 4;
pub const K_CONVEYOR_RIGHT: u8 = 5;
pub const K_CRUMBLING: u8 = 6;
pub const K_DEADLY: u8 = 7;
pub const K_PICKUP: u8 = 8;
pub const K_KEY: u8 = 9;
pub const K_DOOR: u8 = 10;
pub const K_EXIT: u8 = 11;
pub const K_ICE: u8 = 12;

/// How a tile kind stops the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    None,
    /// Stops the player from every side.
    Solid,
    /// Stood on, and jumped up through.
    Platform,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileKind {
    pub name: String,
    /// The character the plain look draws.
    pub symbol: String,
    pub colour: [u8; 3],
    pub block: Block,
    #[serde(default)]
    pub climb: bool,
    /// Pixels a tick it pushes whoever stands on it sideways (negative: left).
    #[serde(default)]
    pub conveyor: i8,
    /// Ticks of standing on it before it gives way; 0 for never.
    #[serde(default)]
    pub crumble: u8,
    /// Whoever stands on it keeps sliding.
    #[serde(default)]
    pub slippery: bool,
    /// Counts towards "all pickups collected".
    #[serde(default)]
    pub pickup: bool,
    /// Opens with a key, pushed against.
    #[serde(default)]
    pub door: bool,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl TileKind {
    pub fn new(name: &str, symbol: &str, colour: [u8; 3], block: Block) -> TileKind {
        TileKind { name: name.into(), symbol: symbol.into(), colour, block, climb: false, conveyor: 0, crumble: 0, slippery: false, pickup: false, door: false, rules: Vec::new() }
    }
}

/// The ready-made ways an actor kind moves. They are not a property of the kind any more: each one is a rule
/// (`Ai::rule`) that an actor kind's section holds, written in the rules language and changeable like any other.
/// A game file from before that has them as `ai`, `speed` and `period`; `Game::migrate` turns those into the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ai {
    Still,
    /// Between its two points, to and fro.
    Patrol,
    /// Along the floor towards the player, stopping at walls and edges.
    Chase,
}

impl Ai {
    /// The ready-made rule: `every <period> ticks: move <speed> between its patrol points` or `walk <speed> towards
    /// the player`. Standing still is no rule at all.
    pub fn rule(self, speed: u8, period: u8) -> Option<Rule> {
        if speed == 0 || period == 0 {
            return None;
        }
        let action = match self {
            Ai::Still => return None,
            Ai::Patrol => Action::Move { by: speed, heading: Heading::Between, floor: false },
            Ai::Chase => Action::Move { by: speed, heading: Heading::Towards, floor: true },
        };
        Some(Rule::new(Event::Every(u16::from(period)), Vec::new(), vec![action]))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorKind {
    pub name: String,
    pub symbol: String,
    pub colour: [u8; 3],
    /// Its box, in pixels.
    pub w: u8,
    pub h: u8,
    /// A lift: the player can stand on its top, is carried by it, and is pushed or crushed by it (GAMEKIT-RULES.md
    /// section 10).
    #[serde(default)]
    pub lift: bool,
    #[serde(default)]
    pub rules: Vec<Rule>,
    /// Only read from game files made before movement was written as rules (`Game::migrate` turns them into rules).
    #[serde(default, rename = "ai", skip_serializing)]
    pub old_ai: Option<Ai>,
    #[serde(default, rename = "speed", skip_serializing)]
    pub old_speed: u8,
    #[serde(default, rename = "period", skip_serializing)]
    pub old_period: u8,
}

impl ActorKind {
    pub fn new(name: &str, symbol: &str, colour: [u8; 3]) -> ActorKind {
        ActorKind { name: name.into(), symbol: symbol.into(), colour, w: 12, h: 14, lift: false, rules: Vec::new(), old_ai: None, old_speed: 0, old_period: 0 }
    }
    /// Whether one of its rules moves it between its two patrol points: the editor places such an actor with its
    /// other end, and draws it as a moving thing.
    pub fn patrols(&self) -> bool {
        self.rules.iter().any(|r| r.actions.iter().any(|a| matches!(a, Action::Move { heading: Heading::Between, .. })))
    }
    /// Whether any rule of it moves it at all (else it stays where it is put).
    pub fn moves(&self) -> bool {
        self.rules.iter().any(|r| r.actions.iter().any(|a| matches!(a, Action::Move { .. })))
    }
}

/// An actor placed in a room: where it starts, and the other end of its patrol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub kind: u8,
    pub x: i16,
    pub y: i16,
    pub x2: i16,
    pub y2: i16,
}

/// Left, right, up and down.
pub const EDGES: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub name: String,
    #[serde(with = "rows")]
    pub cells: Vec<u8>,
    /// Where the player starts (the box's top left).
    pub start: (i16, i16),
    /// The room joined at each edge: left, right, up, down.
    #[serde(default)]
    pub exits: [Option<u16>; EDGES],
    /// The room the exit leads to; none ends the game with a win.
    #[serde(default)]
    pub next: Option<u16>,
    #[serde(default)]
    pub actors: Vec<Actor>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Room {
    pub fn new(name: &str) -> Room {
        Room { name: name.into(), cells: vec![0; ROOM_W * ROOM_H], start: (16, 136), exits: [None; EDGES], next: None, actors: Vec::new(), rules: Vec::new() }
    }
    pub fn get(&self, col: usize, row: usize) -> u8 {
        self.cells.get(row * ROOM_W + col).copied().unwrap_or(0)
    }
    pub fn set(&mut self, col: usize, row: usize, kind: u8) {
        if col < ROOM_W && row < ROOM_H {
            self.cells[row * ROOM_W + col] = kind;
        }
    }
}

mod rows {
    use super::{KIND_CHARS, ROOM_H, ROOM_W};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(cells: &[u8], s: S) -> Result<S::Ok, S::Error> {
        let chars: Vec<char> = KIND_CHARS.chars().collect();
        let rows: Vec<String> = cells.chunks(ROOM_W).map(|row| row.iter().map(|k| chars.get(usize::from(*k)).copied().unwrap_or('?')).collect()).collect();
        rows.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let rows = Vec::<String>::deserialize(d)?;
        if rows.len() != ROOM_H {
            return Err(serde::de::Error::custom(format!("a room has {ROOM_H} rows, this has {}", rows.len())));
        }
        let mut cells = Vec::with_capacity(ROOM_W * ROOM_H);
        for row in &rows {
            if row.chars().count() != ROOM_W {
                return Err(serde::de::Error::custom(format!("a row of a room has {ROOM_W} characters, \"{row}\" has {}", row.chars().count())));
            }
            for c in row.chars() {
                match KIND_CHARS.chars().position(|k| k == c) {
                    Some(k) => cells.push(k as u8),
                    None => return Err(serde::de::Error::custom(format!("'{c}' is not a tile kind's character"))),
                }
            }
        }
        Ok(cells)
    }
}

/// The player's moves: a preset, and its numbers (which can be changed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    /// A committed jump along a fixed table of heights, sideways speed fixed.
    FixedArc,
    /// A short hop, and ladders to climb.
    LaddersAndHop,
    /// A jump the keys steer in the air.
    Steerable,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::FixedArc, Preset::LaddersAndHop, Preset::Steerable];
    pub fn label(self) -> String {
        match self {
            Preset::FixedArc => tr("Fixed arc"),
            Preset::LaddersAndHop => tr("Ladders and hop"),
            Preset::Steerable => tr("Steerable jump"),
        }
        .to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moves {
    pub preset: Preset,
    /// Pixels a tick on the ground and (committed or steered) in the air.
    pub walk_speed: u8,
    /// Pixels up (negative) or down by tick of a jump; after the table, the last number goes on.
    pub jump: Vec<i8>,
    /// The keys steer in the air.
    pub steer: bool,
    pub climb: bool,
    pub climb_speed: u8,
    /// Pixels a tick falling off an edge.
    pub fall_speed: u8,
    /// The most pixels fallen that is survived: from where the player left the ground (walked off an edge or took
    /// off for a jump), or, with `fall_from_top`, from the top of a jump.
    pub max_fall: u16,
    /// A jump's fall is measured from the top of the jump rather than from where it took off, so a jump off a
    /// ledge is a longer fall than walking off it.
    #[serde(default)]
    pub fall_from_top: bool,
}

impl Moves {
    pub fn preset(preset: Preset) -> Moves {
        match preset {
            Preset::FixedArc => Moves { preset, walk_speed: 2, jump: vec![-4, -4, -3, -3, -2, -2, -1, -1, 0, 1, 1, 2, 2, 3, 3, 4], steer: false, climb: false, climb_speed: 1, fall_speed: 3, max_fall: 24, fall_from_top: false },
            Preset::LaddersAndHop => Moves { preset, walk_speed: 2, jump: vec![-3, -2, -2, -1, 0, 1, 2, 2, 3], steer: false, climb: true, climb_speed: 1, fall_speed: 3, max_fall: 32, fall_from_top: false },
            Preset::Steerable => Moves { preset, walk_speed: 2, jump: vec![-4, -4, -3, -3, -2, -2, -1, -1, 0, 1, 1, 2, 2, 3, 3, 4], steer: true, climb: true, climb_speed: 1, fall_speed: 3, max_fall: 32, fall_from_top: false },
        }
    }
}

/// A named state of the player (big, powered, carrying): abilities it sets when taken on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    pub name: String,
    #[serde(default)]
    pub abilities: Vec<(Ability, i32)>,
}

/// A variable the game keeps: the first four are score, lives, air and keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counter {
    pub name: String,
    pub initial: i32,
    pub max: i32,
    /// Shown in the status bar.
    pub show: bool,
}

/// What one machine shows and plays: pictures and sounds kept as files beside the game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// "ZX Spectrum 48K", "ZX Spectrum Next".
    pub machine: String,
    /// A tile map file whose tile number n is the picture of tile kind n.
    #[serde(default)]
    pub tiles: Option<String>,
    /// A picture file for each actor kind's frames (the player first), in Paint's formats.
    #[serde(default)]
    pub sprites: Vec<String>,
    /// A sound effect file for each event, by the event's name.
    #[serde(default)]
    pub sounds: Vec<(String, String)>,
    /// A chip song file (`.lcs`, from the chip tracker): the music that plays from the start of the game.
    #[serde(default)]
    pub music: Option<String>,
    /// More chip songs, by the name `play the music "name"` uses: (name, file).
    #[serde(default)]
    pub songs: Vec<(String, String)>,
    /// Where the status bar goes: "top" or "bottom".
    #[serde(default = "bottom")]
    pub status: String,
    #[serde(default)]
    pub title: Option<String>,
}

fn bottom() -> String {
    "bottom".into()
}

pub const MACHINES: [&str; 2] = ["ZX Spectrum 48K", "ZX Spectrum Next"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub kinds: Vec<TileKind>,
    pub actor_kinds: Vec<ActorKind>,
    pub moves: Moves,
    #[serde(default)]
    pub states: Vec<PlayerState>,
    pub counters: Vec<Counter>,
    /// The game's rules: the defaults a new game has, and its own.
    pub rules: Vec<Rule>,
    /// The rules as written in the rules language (comments and all), kept with the game. When it is empty or no
    /// longer says what the rules are (a room was renamed), the text is made again from the rules.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules_text: String,
    /// The seed of the random generator (not 0).
    pub seed: u16,
    pub rooms: Vec<Room>,
    #[serde(default)]
    pub releases: Vec<Release>,
}

impl Game {
    /// A new platform game: the ready-made kinds, rules and moves, and one room with a floor to play on. The names of
    /// its kinds, actors, counters and room are in English whatever language the menus are in: the rules use them
    /// (`tile "Pickup"`, `add air to score`), and the rules language is always English, so a game reads the same
    /// everywhere.
    pub fn new_platformer(name: &str) -> Game {
        let rule = |event, conds: Vec<Cond>, actions: Vec<Action>| Rule::new(event, conds, actions);
        let mut kinds = vec![
            TileKind::new("Empty", " ", [0, 0, 0], Block::None),
            TileKind::new("Solid", "#", [180, 90, 50], Block::Solid),
            TileKind::new("Platform", "=", [60, 160, 90], Block::Platform),
            TileKind::new("Ladder", "H", [200, 200, 80], Block::None),
            TileKind::new("Conveyor left", "<", [90, 170, 200], Block::Solid),
            TileKind::new("Conveyor right", ">", [90, 170, 200], Block::Solid),
            TileKind::new("Crumbling", "~", [200, 130, 90], Block::Solid),
            TileKind::new("Deadly", "^", [220, 50, 50], Block::None),
            TileKind::new("Pickup", "*", [240, 220, 60], Block::None),
            TileKind::new("Key", "k", [240, 240, 240], Block::None),
            TileKind::new("Door", "D", [150, 100, 200], Block::Solid),
            TileKind::new("Exit", "E", [80, 220, 120], Block::None),
            TileKind::new("Ice", "_", [150, 220, 250], Block::Solid),
        ];
        kinds[usize::from(K_LADDER)].climb = true;
        kinds[usize::from(K_CONVEYOR_LEFT)].conveyor = -1;
        kinds[usize::from(K_CONVEYOR_RIGHT)].conveyor = 1;
        kinds[usize::from(K_CRUMBLING)].crumble = 40;
        kinds[usize::from(K_PICKUP)].pickup = true;
        kinds[usize::from(K_DOOR)].door = true;
        kinds[usize::from(K_ICE)].slippery = true;
        let hurt = |conds: Vec<Cond>| rule(Event::TileTouched, conds, vec![Action::LoseLife]);
        kinds[usize::from(K_DEADLY)].rules = vec![hurt(vec![Cond::AbilityOff(Ability::Invincible)])];
        kinds[usize::from(K_PICKUP)].rules = vec![rule(Event::TileTouched, vec![], vec![Action::Collect, Action::Add { var: VAR_SCORE, by: 100 }, Action::PlaySound("collect".into())])];
        kinds[usize::from(K_KEY)].rules = vec![rule(Event::TileTouched, vec![], vec![Action::ChangeTile { at: Where::Touched, kind: K_EMPTY }, Action::Add { var: VAR_KEYS, by: 1 }, Action::PlaySound("collect".into())])];
        kinds[usize::from(K_EXIT)].rules = vec![rule(Event::TileTouched, vec![Cond::ExitOpen], vec![Action::CompleteRoom])];
        let actor = |name: &str, symbol: &str, colour: [u8; 3], ai: Ai, speed: u8, period: u8| {
            let mut k = ActorKind::new(name, symbol, colour);
            k.rules = vec![rule(Event::ActorTouched, vec![Cond::AbilityOff(Ability::Invincible)], vec![Action::LoseLife])];
            k.rules.extend(ai.rule(speed, period));
            k
        };
        let actor_kinds = vec![actor("Walker", "w", [230, 90, 160], Ai::Patrol, 1, 2), actor("Hunter", "h", [230, 150, 60], Ai::Chase, 1, 3), actor("Spike", "s", [220, 60, 60], Ai::Still, 0, 1)];
        let counter = |name: &str, initial: i32, max: i32, show: bool| Counter { name: name.into(), initial, max, show };
        let rules = vec![
            rule(Event::RoomEntered, vec![], vec![Action::Set { var: VAR_AIR, value: 240 }]),
            rule(Event::Every(10), vec![], vec![Action::Add { var: VAR_AIR, by: -1 }]),
            rule(Event::VarAtMost { var: VAR_AIR, value: 0 }, vec![], vec![Action::LoseLife]),
            rule(Event::AllPickupsCollected, vec![], vec![Action::OpenExit, Action::PlaySound("exit opens".into())]),
            rule(Event::RoomComplete, vec![], vec![Action::AddVar { to: VAR_SCORE, from: VAR_AIR }]),
            rule(Event::FellTooFar, vec![], vec![Action::LoseLife]),
            rule(Event::VarAtLeast { var: VAR_SCORE, value: 10000 }, vec![Cond::Var { var: VAR_LIVES, cmp: Cmp::Lt, value: 9 }], vec![Action::Add { var: VAR_LIVES, by: 1 }, Action::PlaySound("extra life".into())]),
        ];
        let mut room = Room::new("First room");
        for col in 0..ROOM_W {
            room.set(col, 19, K_SOLID);
        }
                Game {
            format: FORMAT.into(),
            version: VERSION,
            name: name.into(),
            kinds,
            actor_kinds,
            moves: Moves::preset(Preset::FixedArc),
            states: Vec::new(),
            counters: vec![counter("score", 0, 65535, true), counter("lives", 3, 9, true), counter("air", 0, 999, true), counter("keys", 0, 9, false)],
            rules,
            rules_text: String::new(),
            seed: 0x5EED,
            rooms: vec![room],
            releases: MACHINES.iter().map(|m| Release { machine: (*m).into(), status: "bottom".into(), ..Release::default() }).collect(),
        }
    }

    /// The game as its file's text.
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default() + "\n"
    }

    pub fn from_text(text: &str) -> Result<Game, String> {
        let game: Game = serde_json::from_str(text).map_err(|e| crate::i18n::tf!("This isn't a game file: {e}"))?;
        if game.format != FORMAT {
            return Err(tr("This isn't a Limoniter game file.").to_string());
        }
        if game.version > VERSION {
            return Err(crate::i18n::tf!("This game file is version {}, which is newer than this Limoniter reads ({VERSION}).", game.version));
        }
        let mut game = game;
        game.migrate();
        game.check()?;
        Ok(game)
    }

    /// Brings a game file from before actors' movement was written as rules up to date: an actor kind's `ai`, `speed`
    /// and `period` become the ready-made rule they stood for.
    pub fn migrate(&mut self) {
        let mut changed = false;
        for k in &mut self.actor_kinds {
            if let Some(ai) = k.old_ai.take() {
                k.rules.extend(ai.rule(k.old_speed, k.old_period));
                changed = true;
            }
            k.old_speed = 0;
            k.old_period = 0;
        }
        if changed {
            // The text no longer says what the rules are: it is written again from them.
            self.rules_text.clear();
        }
    }

    /// What can't be played: too many kinds or variables, a kind or room that isn't there, no rooms.
    pub fn check(&self) -> Result<(), String> {
        if self.rooms.is_empty() {
            return Err(tr("A game needs a room.").to_string());
        }
        if self.kinds.is_empty() || self.kinds.len() > MAX_KINDS {
            return Err(crate::i18n::tf!("A game has 1 to {MAX_KINDS} tile kinds, this has {}.", self.kinds.len()));
        }
        if self.counters.len() < 4 || self.counters.len() > super::rules::MAX_VARS {
            return Err(crate::i18n::tf!("A game has 4 to {} counters, this has {}.", super::rules::MAX_VARS, self.counters.len()));
        }
        if self.moves.jump.is_empty() || self.seed == 0 {
            return Err(tr("The jump table is empty or the seed is 0.").to_string());
        }
        if self.counters.iter().any(|c| c.max > 65535 || c.max < 0 || c.initial < 0 || c.initial > 65535) {
            return Err(tr("A counter's start and most must be from 0 to 65535.").to_string());
        }
        for (i, room) in self.rooms.iter().enumerate() {
            let n = self.rooms.len();
            if room.cells.len() != ROOM_W * ROOM_H || room.cells.iter().any(|k| usize::from(*k) >= self.kinds.len()) {
                return Err(crate::i18n::tf!("Room {} has a cell that isn't a tile kind of the game.", i + 1));
            }
            if room.exits.iter().chain([&room.next]).flatten().any(|r| usize::from(*r) >= n) {
                return Err(crate::i18n::tf!("Room {} leads to a room that isn't there.", i + 1));
            }
            if room.actors.iter().any(|a| usize::from(a.kind) >= self.actor_kinds.len()) {
                return Err(crate::i18n::tf!("Room {} has an actor of a kind that isn't there.", i + 1));
            }
        }
        Ok(())
    }

    /// The rules as text: what was written if it still says what the rules are, else made from the rules.
    pub fn rules_source(&self) -> String {
        let cx = super::lang::Context::of(self);
        if !self.rules_text.is_empty()
            && let Ok((set, _)) = super::lang::read(&self.rules_text, &cx)
            && set == super::lang::RuleSet::of(self)
        {
            return self.rules_text.clone();
        }
        super::lang::print(self)
    }

    /// Reads rules text and, when it has no errors, makes it the game's rules. The problems (and warnings) are returned.
    pub fn set_rules_text(&mut self, text: &str) -> Vec<super::lang::Diag> {
        let cx = super::lang::Context::of(self);
        match super::lang::read(text, &cx) {
            Ok((set, warnings)) => {
                let mut trial = self.clone();
                set.clone().apply(&mut trial);
                if let Err(errors) = super::bytecode::compile(&trial) {
                    return errors.into_iter().map(|message| super::lang::Diag { line: 0, start: 0, end: 1, message, warning: false, fix: None }).collect();
                }
                set.apply(self);
                self.rules_text = text.to_string();
                warnings
            }
            Err(errors) => errors,
        }
    }

    /// The names rules are described with.
    pub fn names(&self) -> super::rules::Names {
        super::rules::Names {
            vars: self.counters.iter().map(|c| c.name.clone()).collect(),
            rooms: self.rooms.iter().map(|r| r.name.clone()).collect(),
            kinds: self.kinds.iter().map(|k| k.name.clone()).collect(),
            actors: self.actor_kinds.iter().map(|k| k.name.clone()).collect(),
            states: self.states.iter().map(|s| s.name.clone()).collect(),
        }
    }

    /// How much of the 8-bit machines' limits the game uses: (what, used, the most).
    pub fn limits(&self) -> Vec<(String, usize, usize)> {
        let rules = self.rules.len() + self.rooms.iter().map(|r| r.rules.len()).sum::<usize>() + self.kinds.iter().map(|k| k.rules.len()).sum::<usize>() + self.actor_kinds.iter().map(|k| k.rules.len()).sum::<usize>();
        vec![
            (tr("Rooms").to_string(), self.rooms.len(), 64),
            (tr("Tile kinds").to_string(), self.kinds.len(), MAX_KINDS),
            (tr("Actor kinds").to_string(), self.actor_kinds.len(), 16),
            (tr("Counters").to_string(), self.counters.len(), super::rules::MAX_VARS),
            (tr("Rules").to_string(), rules, super::bytecode::MAX_RULES),
            (tr("Bytes of rule code").to_string(), super::bytecode::compile(self).map_or(0, |p| p.code.len()), super::bytecode::MAX_CODE),
            (tr("Names for sounds, music and messages").to_string(), super::bytecode::compile(self).map_or(0, |p| p.strings.len()), super::bytecode::MAX_STRINGS),
            (tr("Actors in a room").to_string(), self.rooms.iter().map(|r| r.actors.len()).max().unwrap_or(0), 8),
        ]
    }

    #[allow(dead_code)]
    pub fn release(&self, machine: &str) -> Option<&Release> {
        self.releases.iter().find(|r| r.machine == machine)
    }
}

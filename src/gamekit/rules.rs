//! The game kit's rules as data: an event, conditions and actions. The simulator walks these; a later bytecode
//! compiler can replace the walker without changing the simulator. Described exactly in GAMEKIT-RULES.md.

use crate::i18n::tr;
use serde::{Deserialize, Serialize};

/// A variable's number. The first four are every game's own: score, lives, air and keys.
pub type VarId = u8;
pub const VAR_SCORE: VarId = 0;
pub const VAR_LIVES: VarId = 1;
pub const VAR_AIR: VarId = 2;
pub const VAR_KEYS: VarId = 3;
/// The most variables a game has (8-bit machines hold them in a table of this size).
pub const MAX_VARS: usize = 16;
/// The most timers.
pub const MAX_TIMERS: usize = 4;

/// Values the physics reads each tick; actions change them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ability {
    /// 0 off; otherwise the speed in pixels a tick: up, down, left and right with the keys, no gravity.
    Fly,
    /// How many more jumps in the air.
    DoubleJump,
    /// 1: rules that hurt the player are asked first (a condition in them says so).
    Invincible,
    /// Pixels a tick on the ground.
    WalkSpeed,
    /// The rising part of a jump, in percent of the table.
    JumpHeight,
    /// 0 off; otherwise the most pixels a tick it falls at.
    SlowFall,
    /// 1: ladders can be climbed.
    Climb,
}

pub const ABILITIES: [Ability; 7] = [Ability::Fly, Ability::DoubleJump, Ability::Invincible, Ability::WalkSpeed, Ability::JumpHeight, Ability::SlowFall, Ability::Climb];

impl Ability {
    pub fn index(self) -> usize {
        ABILITIES.iter().position(|a| *a == self).unwrap_or(0)
    }
    pub fn label(self) -> String {
        match self {
            Ability::Fly => tr("flying"),
            Ability::DoubleJump => tr("double jump"),
            Ability::Invincible => tr("invincible"),
            Ability::WalkSpeed => tr("walk speed"),
            Ability::JumpHeight => tr("jump height"),
            Ability::SlowFall => tr("slow fall"),
            Ability::Climb => tr("climbing"),
        }
        .to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    #[allow(dead_code)]
    pub const ALL: [Cmp; 6] = [Cmp::Eq, Cmp::Ne, Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    GameStart,
    RoomEntered,
    RoomComplete,
    /// Every this many ticks (the tick number a multiple of it).
    Every(u16),
    /// A variable went from below the value to at least it.
    VarAtLeast { var: VarId, value: i32 },
    /// A variable went from above the value to at most it.
    VarAtMost { var: VarId, value: i32 },
    /// The player's box overlaps a cell of the kind whose rule it is.
    TileTouched,
    /// The player's box overlaps the actor of the kind whose rule it is.
    ActorTouched,
    AllPickupsCollected,
    Landed,
    FellTooFar,
    Jumped,
    Died,
    TimerExpired(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cond {
    Var { var: VarId, cmp: Cmp, value: i32 },
    AbilityOn(Ability),
    AbilityOff(Ability),
    InRoom(u16),
    /// A seeded random byte is below this (of 256).
    Chance(u8),
    ExitOpen,
    ExitClosed,
    /// The player's state is this one.
    InState(u8),
    /// An actor's: one pixel ahead of it (the way it faces) is a wall or the edge of the room.
    BlockedAhead,
    /// An actor's: one pixel ahead of it, the cell under its leading edge has nothing to stand on.
    NoFloorAhead,
    /// An actor's: the player is within this many pixels, across and down (measured from the top lefts).
    PlayerWithin(u8),
    /// An actor's: the player's box and its box overlap in height, so they are on the same level.
    PlayerLevel,
}

/// Where an actor's move goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Heading {
    /// The way it faces.
    Forward,
    /// Along x (and, unless it keeps to the floor, y) to where the player is.
    Towards,
    /// The other way.
    Away,
    Left,
    Right,
    Up,
    Down,
    /// To and fro between its two patrol points (the start and the other end placed in the room).
    Between,
}

impl Heading {
    pub const ALL: [Heading; 8] = [Heading::Forward, Heading::Towards, Heading::Away, Heading::Left, Heading::Right, Heading::Up, Heading::Down, Heading::Between];
    /// Its number in the bytecode.
    pub fn code(self) -> u8 {
        Heading::ALL.iter().position(|h| *h == self).unwrap_or(0) as u8
    }
}

/// Where a tile action works: the cell that raised the event, or one named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Where {
    Touched,
    At { col: u8, row: u8 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Set { var: VarId, value: i32 },
    Add { var: VarId, by: i32 },
    /// Adds one variable to another (bonus for air left).
    AddVar { to: VarId, from: VarId },
    SetAbility { ability: Ability, value: i32 },
    /// Sets an ability for so many ticks, then puts back what it was.
    AbilityFor { ability: Ability, value: i32, ticks: u16 },
    SetState(u8),
    OpenExit,
    CloseExit,
    /// Opens every door in the room.
    OpenDoors,
    ChangeTile { at: Where, kind: u8 },
    /// Takes the touched cell away (it becomes kind 0) and counts a pickup collected if it was one.
    Collect,
    /// Removes the actor that raised the event.
    RemoveActor,
    AddActor { kind: u8, x: i16, y: i16 },
    Teleport { room: u16, x: i16, y: i16 },
    PlaySound(String),
    PlayMusic(String),
    Message(String),
    StartTimer { timer: u8, ticks: u16 },
    StopTimer(u8),
    FlashBorder(u8),
    LoseLife,
    CompleteRoom,
    WinGame,
    LoseGame,
    /// An actor's: moves it `by` pixels, one at a time, the way `heading` says. Each pixel stops at a wall or the edge
    /// of the room; `floor` (walking) also stops at the end of its floor. Facing forward it turns round where it stops.
    Move { by: u8, heading: Heading, floor: bool },
    /// An actor's: faces the other way.
    TurnRound,
    /// An actor's: faces where the player is (along x).
    FacePlayer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub event: Event,
    #[serde(default)]
    pub conds: Vec<Cond>,
    pub actions: Vec<Action>,
}

impl Rule {
    pub fn new(event: Event, conds: Vec<Cond>, actions: Vec<Action>) -> Rule {
        Rule { event, conds, actions }
    }

}

/// The names the descriptions use.
#[derive(Default)]
pub struct Names {
    pub vars: Vec<String>,
    pub rooms: Vec<String>,
    pub kinds: Vec<String>,
    pub actors: Vec<String>,
    pub states: Vec<String>,
}

impl Names {
    pub fn var(&self, v: VarId) -> String {
        self.vars.get(usize::from(v)).cloned().unwrap_or_else(|| format!("#{v}"))
    }
}

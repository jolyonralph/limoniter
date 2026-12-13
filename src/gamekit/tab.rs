//! The designer's state and what editing does (no drawing): rooms, painting with tile kinds, actors, undo.

use super::game::*;
use super::play::Play;
use crate::i18n::tr;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Line,
    Rect,
    Fill,
    Pick,
    Start,
    Actor,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Pencil, Tool::Line, Tool::Rect, Tool::Fill, Tool::Pick, Tool::Start, Tool::Actor];
    pub fn label(self) -> String {
        match self {
            Tool::Pencil => tr("Pencil"),
            Tool::Line => tr("Line"),
            Tool::Rect => tr("Rectangle"),
            Tool::Fill => tr("Fill"),
            Tool::Pick => tr("Pick"),
            Tool::Start => tr("Player start"),
            Tool::Actor => tr("Actor"),
        }
        .to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Moves,
    Rules,
    Kinds,
    Actors,
    Releases,
}

impl Panel {
    pub const ALL: [Panel; 5] = [Panel::Moves, Panel::Rules, Panel::Kinds, Panel::Actors, Panel::Releases];
    pub fn label(self) -> String {
        match self {
            Panel::Moves => tr("Moves"),
            Panel::Rules => tr("Rules"),
            Panel::Kinds => tr("Tiles"),
            Panel::Actors => tr("Actors"),
            Panel::Releases => tr("Releases"),
        }
        .to_string()
    }
}

/// What the tab asks of the window around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameAct {
    Save,
    /// Open a file (a release's tile map) for editing in Paint.
    EditInPaint(PathBuf),
    /// Make a starting tile map for a release at this path, then edit it in Paint.
    MakeTileMap(usize),
    SaveRecording,
    OpenRecording,
    /// Build a release (the machine's index in the game's releases): its tape and the source it is made from, beside the game.
    BuildRelease(usize),
    /// Open the rules text as a text tab of its own (a copy to read or keep).
    OpenRulesText(String),
    /// F9 was asked which release to run, and the answer (the machine's name), kept for the next F9 if `remember`.
    RunRelease { machine: String, remember: bool },
}

/// The rules text as it is being typed, and what the checker said about it.
#[derive(Default)]
pub struct RulesEdit {
    pub text: String,
    pub diags: Vec<super::lang::Diag>,
    /// The tab's revision this text was made for: when the game changes some other way, the text is made again.
    pub seen: u64,
    /// Completions on offer: the word being typed, where it starts (a character), and what could replace it.
    pub suggest: Vec<String>,
    pub prefix_at: usize,
    pub prefix_len: usize,
    pub show_code: bool,
    pub wrote: bool,
}

pub struct GameTab {
    pub game: Game,
    pub revision: u64,
    saved_revision: u64,
    undo: Vec<Game>,
    redo: Vec<Game>,
    pub room: usize,
    pub tool: Tool,
    pub kind: u8,
    pub actor_kind: u8,
    pub actor: Option<usize>,
    pub panel: Panel,
    pub filled: bool,
    /// Which release's pictures are shown: none is the plain look.
    pub look: Option<usize>,
    pub zoom: u32,
    /// The folder the game's file is in (its releases' files are beside it).
    pub folder: Option<PathBuf>,
    pub said: String,
    pub acts: Vec<GameAct>,
    pub play: Option<Box<Play>>,
    pub grid: bool,
    /// The Rules panel's text being edited.
    pub rules_edit: Option<RulesEdit>,
    /// What the pointer is doing on the room: the cell it began at.
    pub(super) drag: Option<(usize, usize)>,
    pub(super) gesture_pushed: bool,
    pub look_cache: Option<super::ui::LookCache>,
    /// Which release F9 runs, once the person has said to keep the choice (a machine's name).
    pub run_release: Option<String>,
    /// The release the F9 now running is for.
    pub run_now: Option<String>,
    /// F9 is asking which release to run.
    pub asking_release: bool,
    /// A quiet note under the game's name when a software catalogue has a title called the same (set by the window).
    pub title_note: Option<String>,
    /// The ask's tick box: keep the answer.
    pub remember_release: bool,
}

impl GameTab {
    pub fn new(game: Game) -> GameTab {
        GameTab {
            game,
            revision: 0,
            saved_revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            room: 0,
            tool: Tool::Pencil,
            kind: K_SOLID,
            actor_kind: 0,
            actor: None,
            panel: Panel::Moves,
            filled: false,
            look: None,
            zoom: 0,
            folder: None,
            said: String::new(),
            acts: Vec::new(),
            play: None,
            grid: true,
            rules_edit: None,
            drag: None,
            gesture_pushed: false,
            look_cache: None,
            run_release: None,
            run_now: None,
            asking_release: false,
            title_note: None,
            remember_release: true,
        }
    }

    pub fn is_modified(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    /// Call before changing the game: keeps what it was, to undo to.
    pub fn snapshot(&mut self) {
        self.undo.push(self.game.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.revision += 1;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(game) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.game, game));
        self.revision += 1;
        self.fit();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(game) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.game, game));
        self.revision += 1;
        self.fit();
        true
    }

    /// The game was changed by a panel's widgets: what it was is kept for undo, once for a drag or a typed word.
    pub fn note_change(&mut self, before: Game) {
        if !self.gesture_pushed {
            self.undo.push(before);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.gesture_pushed = true;
        self.revision += 1;
    }

    /// After the game changed under the selections: keep them inside it.
    pub fn fit(&mut self) {
        self.room = self.room.min(self.game.rooms.len() - 1);
        self.kind = self.kind.min(self.game.kinds.len() as u8 - 1);
        self.actor_kind = self.actor_kind.min(self.game.actor_kinds.len().saturating_sub(1) as u8);
        if self.actor.is_some_and(|a| a >= self.game.rooms[self.room].actors.len()) {
            self.actor = None;
        }
    }

    pub fn room_mut(&mut self) -> &mut Room {
        &mut self.game.rooms[self.room]
    }

    // ---------- Painting ----------

    pub fn paint_cell(&mut self, col: usize, row: usize, kind: u8) {
        if col < ROOM_W && row < ROOM_H && usize::from(kind) < self.game.kinds.len() {
            self.room_mut().set(col, row, kind);
        }
    }

    /// The cells on the line between two cells (Bresenham), both ends included.
    pub fn line_cells(a: (usize, usize), b: (usize, usize)) -> Vec<(usize, usize)> {
        let (mut x, mut y) = (a.0 as i32, a.1 as i32);
        let (x1, y1) = (b.0 as i32, b.1 as i32);
        let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
        let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
        let mut err = dx + dy;
        let mut out = Vec::new();
        loop {
            out.push((x as usize, y as usize));
            if x == x1 && y == y1 {
                return out;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    pub fn rect_cells(a: (usize, usize), b: (usize, usize), filled: bool) -> Vec<(usize, usize)> {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let mut out = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if filled || x == x0 || x == x1 || y == y0 || y == y1 {
                    out.push((x, y));
                }
            }
        }
        out
    }

    pub fn flood_fill(&mut self, col: usize, row: usize, kind: u8) {
        if col >= ROOM_W || row >= ROOM_H {
            return;
        }
        let target = self.game.rooms[self.room].get(col, row);
        if target == kind {
            return;
        }
        let mut stack = vec![(col, row)];
        while let Some((c, r)) = stack.pop() {
            if self.game.rooms[self.room].get(c, r) != target {
                continue;
            }
            self.room_mut().set(c, r, kind);
            if c > 0 {
                stack.push((c - 1, r));
            }
            if c + 1 < ROOM_W {
                stack.push((c + 1, r));
            }
            if r > 0 {
                stack.push((c, r - 1));
            }
            if r + 1 < ROOM_H {
                stack.push((c, r + 1));
            }
        }
    }

    // ---------- Things placed ----------

    /// The player starts standing in the cell: feet at its bottom.
    pub fn place_start(&mut self, col: usize, row: usize) {
        let (x, y) = Self::standing(col, row, PLAYER_H);
        self.room_mut().start = (x, y);
    }

    fn standing(col: usize, row: usize, h: i32) -> (i16, i16) {
        (((col * 8) as i32).min(PIX_W - 8) as i16, (((row as i32 + 1) * 8) - h).max(0) as i16)
    }

    /// An actor of the selected kind standing in a cell, patrolling to another cell (or staying).
    pub fn place_actor(&mut self, col: usize, row: usize, to: (usize, usize)) -> usize {
        let kind = self.actor_kind;
        let Some(k) = self.game.actor_kinds.get(usize::from(kind)) else { return 0 };
        let h = i32::from(k.h);
        let (x, y) = Self::standing(col, row, h);
        let (x2, y2) = if k.patrols() {
            // The patrol runs along the longer way the pointer went.
            let (tx, ty) = Self::standing(to.0, to.1, h);
            if (to.0 as i32 - col as i32).abs() >= (to.1 as i32 - row as i32).abs() { (tx, y) } else { (x, ty) }
        } else {
            (x, y)
        };
        let room = self.room_mut();
        room.actors.push(Actor { kind, x, y, x2, y2 });
        room.actors.len() - 1
    }

    /// The actor whose box holds a cell's middle, the last placed first.
    pub fn actor_at(&self, col: usize, row: usize) -> Option<usize> {
        let (px, py) = (col as i32 * 8 + 4, row as i32 * 8 + 4);
        let room = &self.game.rooms[self.room];
        (0..room.actors.len()).rev().find(|&i| {
            let a = &room.actors[i];
            let k = &self.game.actor_kinds[usize::from(a.kind)];
            let (w, h) = (i32::from(k.w), i32::from(k.h));
            [(a.x, a.y), (a.x2, a.y2)].iter().any(|(x, y)| px >= i32::from(*x) && px < i32::from(*x) + w && py >= i32::from(*y) && py < i32::from(*y) + h)
        })
    }

    // ---------- Rooms ----------

    pub fn add_room(&mut self) {
        let n = self.game.rooms.len() + 1;
        let mut room = Room::new(&crate::i18n::tf!("Room {n}"));
        for col in 0..ROOM_W {
            room.set(col, 19, K_SOLID);
        }
        room.start = (16, 136);
        // The room before it leads on to it.
        let new_index = self.game.rooms.len() as u16;
        if let Some(last) = self.game.rooms.last_mut()
            && last.next.is_none()
        {
            last.next = Some(new_index);
        }
        self.game.rooms.push(room);
        self.room = self.game.rooms.len() - 1;
        self.actor = None;
    }

    pub fn copy_room(&mut self) {
        let mut room = self.game.rooms[self.room].clone();
        room.name = crate::i18n::tf!("{} copy", room.name);
        self.game.rooms.insert(self.room + 1, room);
        self.shift_refs(self.room + 1, 1);
        self.room += 1;
        self.actor = None;
    }

    /// Deleting the only room is refused.
    pub fn delete_room(&mut self) -> bool {
        if self.game.rooms.len() <= 1 {
            return false;
        }
        let gone = self.room;
        self.game.rooms.remove(gone);
        for r in &mut self.game.rooms {
            for e in r.exits.iter_mut().chain([&mut r.next]) {
                match *e {
                    Some(t) if usize::from(t) == gone => *e = None,
                    Some(t) if usize::from(t) > gone => *e = Some(t - 1),
                    _ => {}
                }
            }
        }
        self.room = self.room.min(self.game.rooms.len() - 1);
        self.actor = None;
        true
    }

    /// Rooms from `from` on have moved up by `by`: what points at them follows.
    fn shift_refs(&mut self, from: usize, by: u16) {
        for r in self.game.rooms.iter_mut() {
            for e in r.exits.iter_mut().chain([&mut r.next]) {
                if let Some(t) = e
                    && usize::from(*t) >= from
                {
                    *t += by;
                }
            }
        }
    }

    pub fn move_room(&mut self, up: bool) {
        let i = self.room;
        let j = if up { i.checked_sub(1) } else { (i + 1 < self.game.rooms.len()).then_some(i + 1) };
        let Some(j) = j else { return };
        self.game.rooms.swap(i, j);
        for r in &mut self.game.rooms {
            for e in r.exits.iter_mut().chain([&mut r.next]) {
                match *e {
                    Some(t) if usize::from(t) == i => *e = Some(j as u16),
                    Some(t) if usize::from(t) == j => *e = Some(i as u16),
                    _ => {}
                }
            }
        }
        self.room = j;
    }

    /// Joins this room's edge to another room, and that room's opposite edge back.
    pub fn join(&mut self, edge: usize, other: Option<usize>) {
        let me = self.room;
        let back = [1, 0, 3, 2][edge];
        if let Some(old) = self.game.rooms[me].exits[edge].map(usize::from)
            && self.game.rooms[old].exits[back] == Some(me as u16)
        {
            self.game.rooms[old].exits[back] = None;
        }
        self.game.rooms[me].exits[edge] = other.map(|o| o as u16);
        if let Some(o) = other {
            self.game.rooms[o].exits[back] = Some(me as u16);
        }
    }

    pub fn delete_actor(&mut self) {
        if let Some(i) = self.actor.take()
            && i < self.game.rooms[self.room].actors.len()
        {
            self.snapshot();
            self.game.rooms[self.room].actors.remove(i);
        }
    }

    // ---------- Kinds ----------

    pub fn add_tile_kind(&mut self) -> bool {
        if self.game.kinds.len() >= MAX_KINDS {
            return false;
        }
        let n = self.game.kinds.len();
        let mut k = TileKind::new(&crate::i18n::tf!("Tile {n}"), "?", [200, 200, 200], Block::Solid);
        k.colour = [100 + (n as u8 * 37) % 150, 100 + (n as u8 * 71) % 150, 100 + (n as u8 * 113) % 150];
        self.game.kinds.push(k);
        self.kind = n as u8;
        true
    }

    pub fn add_actor_kind(&mut self) {
        let n = self.game.actor_kinds.len();
        let mut k = self.game.actor_kinds.first().cloned().unwrap_or_else(|| {
            let mut k = ActorKind::new("", "a", [200, 100, 100]);
            k.rules.extend(Ai::Patrol.rule(1, 2));
            k
        });
        k.name = crate::i18n::tf!("Actor {n}");
        self.game.actor_kinds.push(k);
        self.actor_kind = n as u8;
    }

    // ---------- Play ----------

    pub fn start_play(&mut self) {
        let mut play = Play::new(&self.game);
        play.start_audio(&self.game, self.folder.clone());
        self.play = Some(Box::new(play));
    }

    pub fn stop_play(&mut self) {
        if let Some(p) = &self.play {
            p.audio.remember();
        }
        self.play = None;
    }
}

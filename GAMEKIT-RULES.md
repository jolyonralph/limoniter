# The game kit's reference rules (platformers)

This is the exact definition of the rules that `src/gamekit/sim.rs` runs: `step(&Game, &mut State, input)`, once every
1/50 s. Every runtime (the Z80 one first) implements it from this text and is tested against the reference, tick for
tick, on the same game and the same recorded inputs. Everything is whole numbers: positions in logical pixels, no
floating point anywhere. A number is an `i32` here; a runtime may use 8 or 16 bits where the values allow.

## 1 The playfield

- A room is 32 x 20 cells; a cell is 8 x 8 pixels; the playfield is 256 x 160 pixels, (0,0) at the top left, y down.
- A cell holds a **tile kind** number (0 to 61). Cell (col,row) is at index `row*32+col`. Cells outside the room are
  kind 0 (empty, nothing happens there).
- The player's **box** is 8 x 16 pixels; (x,y) is its top left. (Its sprite is 16 x 16, drawn at (x-4,y).) The box covers
  cells `x/8 .. (x+7)/8` across and `y/8 .. (y+15)/8` down (integer division, rounding down).
- An actor's box is `w x h` from its kind (default 12 x 14); (x,y) is its top left. Its sprite is 16 x 16, drawn at
  (x + w/2 - 8, y + h - 16).
- The feet are at `y + 16`. The player **stands** on a cell when `(y+16) mod 8 = 0`, `(y+16)/8 < 20`, and one of the
  cells in the row `(y+16)/8` under the box's columns *supports* (see 2). It stands on a **lift** (section 10) when an
  actor of a lift kind is alive with its `y` equal to the player's feet (`y + 16`) and its box overlaps the player's across
  (`px < ax + w` and `ax < px + 8`). To *stand* is either; crumbling floors, ice and conveyors (section 5) care only about
  standing on cells.

## 2 Tile kinds (data)

A kind has:

| field | meaning |
|---|---|
| `block` | `none`; `solid` (stops the box from every side); `platform` (stood on from above only) |
| `climb` | a ladder or rope |
| `conveyor` | pixels a tick it pushes whoever stands on it sideways, negative = left (0 none) |
| `crumble` | ticks of standing before it gives way (0 never) |
| `slippery` | whoever stands on it keeps sliding |
| `pickup` | counts towards "all pickups collected" |
| `door` | with `block: solid`: opens with a key when pushed against |
| `rules` | rules that run when its event is raised for a cell of this kind (section 7) |

A cell **supports** the player when its kind's `block` is not `none`, or its kind is `climb` and the cell above it is not
`climb` (the top of a ladder is stood on). A cell **blocks** sideways and upwards only when `block = solid`.

The ready-made kinds of a new game are numbered: 0 empty, 1 solid, 2 platform, 3 ladder, 4 conveyor left (`-1`),
5 conveyor right (`+1`), 6 crumbling (`40`), 7 deadly, 8 pickup, 9 key, 10 door, 11 exit, 12 ice. They are data like any
other kind: deadly, pickup, key and exit are rules (section 8). A game may add kinds (up to 62) and change any.

## 3 Input

Input is one byte: left 1, right 2, up 4, down 8, jump 16, use 32, restart-room 128 (not a key: a recording holds it so
a replay restarts the room at the same tick). `dir = right - left` (-1, 0 or 1). A jump is **pressed** when its bit is
set and was not set in the previous tick's input.

## 4 State

Room number; the room's 640 cells (a copy: they change in play); crumbling counters `(cell, ticks)` (at most 32);
player x, y, facing (-1 or 1, set by any non-zero `dir`), mode, jump index, air direction, `fall_from`, jumps left,
slide direction; the **abilities** (below); timed abilities (at most 8); the player state number; the **variables**
(table of up to 16, each 0 to its `max`); four timers (ticks left, 0 = stopped); the actors; `exit_open`;
`pickups_left`; `tick`; the phase; the random generator (16 bits); the previous input; the event queue; the pending
outcomes.

**Abilities** (values the physics reads; a rule changes them with `SetAbility`/`AbilityFor`):

| ability | starts as | meaning |
|---|---|---|
| fly | 0 | 0 off; otherwise speed in pixels a tick: free movement, no gravity |
| double jump | 0 | jumps allowed in the air after the first |
| invincible | 0 | read by conditions in rules that hurt (`invincible is off`) |
| walk speed | `moves.walk_speed` | pixels a tick on the ground and sideways in the air |
| jump height | 100 | percent of the jump table's rising numbers |
| slow fall | 0 | 0 off; otherwise the most pixels a tick it falls or descends at |
| climb | 1 if `moves.climb` | ladders can be grabbed |

**Variables**: 0 score, 1 lives, 2 air, 3 keys, then the game's own counters. Each starts at its counter's `initial`
and is always kept between 0 and its `max` (a value outside is clamped when it is set). When setting a variable
changes it from `old` to `new` the tick raises a *crossing* (section 6).

**Phase**: playing; dying (ticks left, from 50); game over; won. In game over and won, `step` does nothing at all.

**Random numbers**: a 16-bit generator seeded with the game's `seed`. One draw is
`x ^= x << 7; x ^= x >> 9; x ^= x << 8` (all 16-bit, shifts drop high bits) and the number drawn is `x >> 8` (0 to 255).
It is drawn only when a `Chance(n)` condition is evaluated, true when the number is below `n`.

## 5 Moves

The player has a **mode**: ground, jump, fall, climb or fly. The game's `moves` hold: `walk_speed`, the `jump` table
(a list of signed pixel moves a tick, negative up; after its last entry the last entry goes on), `steer`, `climb`,
`climb_speed`, `fall_speed`, `max_fall`, `fall_from_top` (whether a jump's fall is measured from the top of the jump
rather than from where it took off; no unless set). The presets fill these (with `fall_from_top` no):

| preset | walk | jump table | steer | climb | climb speed | fall speed | max fall |
|---|---|---|---|---|---|---|---|
| fixed arc | 2 | -4,-4,-3,-3,-2,-2,-1,-1,0,1,1,2,2,3,3,4 | no | no | 1 | 3 | 24 |
| ladders and hop | 2 | -3,-2,-2,-1,0,1,2,2,3 | no | yes | 1 | 3 | 32 |
| steerable | 2 | same as fixed arc | yes | yes | 1 | 3 | 32 |

**One pixel steps.** Every move is made one pixel at a time, stopping at the first pixel that is blocked:

- `move_x(d)` (d = -1 or 1): the new x is `x+d`. If it puts the box outside 0..256 the move is refused, and if the room
  has a room joined at that edge (left, right) the player will leave by it (section 9). Otherwise if the new box
  overlaps a cell with `block = solid` the move is refused, and: every overlapped solid cell with `door` is a door;
  if there is one and keys > 0 then keys goes down by 1 and all of those doors become kind 0 (so the next tick passes).
  Otherwise x becomes the new x.
- `move_y(d, free)` (d = -1 up, 1 down): the new y is `y+d`. If new y < 0 the move is refused and the player will leave
  by the top edge if joined. If new y + 16 > 160: with a room joined at the bottom the player will leave by it;
  otherwise the event FellTooFar is raised and y becomes 144; the move is refused. For d = 1 and not `free`: refused if the
  player is standing now. Refused if the new box overlaps a solid cell. Otherwise y becomes the new y.
  (`free` is flying and climbing: they don't land.)

**A tick of the player**, in this order, with `dir`, `walk` = the walk speed ability (not below 0):

1. If fly > 0 and the mode isn't fly, the mode becomes fly. If fly <= 0 and the mode is fly it becomes fall
   (`fall_from = y`, air direction 0).
2. If jump is pressed, the mode is jump or fall and jumps left > 0: jumps left goes down by 1, the mode becomes jump,
   the jump index 0, the air direction becomes `dir` when `steer` is on (else it stays); raise Jumped.
3. In ground mode:
   - not standing: the mode becomes fall, `fall_from = y`, air direction 0;
   - else if jump is held: mode jump, jump index 0, air direction `dir`, `fall_from = y`, jumps left = the double jump
     ability; raise Jumped;
   - else if climb > 0 and up or down is held and a ladder can be taken (below): mode climb.
4. By mode:
   - **ground**: (the cells under the box are none at all when it stands on a lift and not on a cell) if the cell supporting the box (those under it) is slippery: a non-zero `dir` sets the slide direction to
     it; with none, the move direction is the slide direction. Otherwise slide = 0 and the move direction is `dir`. Then
     `walk` times `move_x(direction)` (a refused move sets slide to 0). Then the conveyor: the first supporting cell
     under the box (leftmost first) with a non-zero `conveyor` gives `c`; `|c|` times `move_x(sign c)`.
   - **jump**: direction is `dir` if `steer` else the air direction. `walk` times `move_x` (not at all if the direction
     is 0: a move of no pixels is not made). Then `dy` = the table entry
     at the jump index (the last when past the end); if negative `dy = dy * jump_height / 100` (integer division towards
     zero); if slow fall > 0 and `dy` > slow fall, `dy = slow fall`. The jump index goes up by 1. Then `|dy|` times
     `move_y(sign dy)`; a refused upward move sets the jump index to the first table entry that is >= 0 and stops; a
     refused downward move is a landing. If `fall_from_top` and `dy <= 0` then `fall_from = y` (so the fall is measured
     from the top of the jump; without it `fall_from` stays where the jump took off). It lands also when `dy >= 0` and
     the player is standing.
   - **fall**: direction as in jump; `walk` times `move_x` (not if the direction is 0); then `fall_speed` (or slow fall if lower and > 0) times
     `move_y(1)`; a refused move is a landing; it lands also if standing afterwards.
   - **climb**: let *on* = a climb cell at the box's middle column `(x+4)/8` in row `(y+15)/8` (up) or row `(y+16)/8`
     (down). If jump is held, or neither is on, or (`dir != 0` and standing) the climb ends: jump held and on: mode jump
     as in step 3; else standing: ground; else fall. Otherwise with `v = down - up`, `climb_speed` times: if `v < 0` and
     up is on, `move_y(-1, free)`; if `v > 0` and down is on, `move_y(1, free)`.
   - **fly**: `fly` times: `move_x(dir)` if `dir != 0`, then `move_y(down - up, free)` if not 0.
5. If the mode is ground or climb and the player is standing on a cell: **crumble**: for each column cell under the box, left to
   right, that supports and whose kind has `crumble > 0`: find or add its counter, add 1, and when it reaches the kind's
   `crumble` remove the counter and set the cell to kind 0.

**A landing**: `dist = y - fall_from`; mode ground; jumps left = the double jump ability; air direction 0; raise Landed;
if `dist > max_fall` raise FellTooFar.

**Taking a ladder**: for up the ladder test uses row `(y+15)/8`, for down row `(y+16)/8`, in column `(x+4)/8`; it must be a
climb cell. Then x becomes `column*8` if that doesn't overlap a solid cell (else the grab fails).

## 6 Events and the order of a tick

The tick, in this order. `tick` is first increased by 1.

0. If the input has restart-room and the phase is playing or dying: abilities go back to their starts, timed abilities
   and the player state are cleared, the current room is entered again at its start (section 9), pending outcomes are
   resolved, the tick ends (the previous input is kept).
   If the phase is dying: ticks left go down by 1; at 0 the death is finished (below); the tick ends. Game over and won:
   nothing.
1. **Timers**: each running timer goes down by 1; one reaching 0 raises TimerExpired(n). **Timed abilities** go down by 1;
   at 0 the ability gets its old value back.
2. Raise the tick event; **handle the queue**.
3. **The player** (section 5).
4. **Leaving by an edge**, if the player's moves chose one: left -> the other room, x = 248, same y; right -> x = 0;
   top -> y = 144, same x; bottom -> y = 0 (section 9).
5. **Touching cells**: for each cell the player's box overlaps, in reading order (row, then column), whose kind has a rule
   on TileTouched: raise TileTouched about that cell.
6. **Actors move** (section 10: each live actor, in order, runs the `every` rules of its kind that are due; lifts carry or
   push the player), then for each actor in order that is alive and whose box overlaps the player's box
   (`px < ax+w && ax < px+8 && py < ay+h && ay < py+16`) raise ActorTouched about it.
7. **Handle the queue.**
8. **Outcomes**: up to 4 times: won/lost-game flags set the phase; with the phase not playing the rest is dropped.
   Else if a death is pending (LoseLife was run): other pending room changes are dropped, the phase becomes dying (50),
   lives go down by 1 (clamped at 0), Died is raised and the queue handled. Else if the room is complete (CompleteRoom
   was run): RoomComplete is raised and handled, then the room's `next` is entered (section 9), or with none the phase
   becomes won. Else if a teleport is pending, that room is entered at the given place. Else stop.
9. The previous input is set to this input.

**Finishing a death** (when dying runs out): with lives = 0 the phase becomes game over. Otherwise abilities go back to
their starts, timed abilities and the player state are cleared, the phase is playing and the current room is entered at
its start (section 9); pending outcomes are resolved.

**Raised events** go into a queue (at most 64 held, the rest are lost). **Handling the queue** takes events from the
front, in order, at most **32** a tick (the rest are dropped), and for each runs every rule whose event matches (section
7), then continues with what the rules raised, which went to the back. Events raised in section 5 (Jumped, Landed,
FellTooFar) wait in the queue until step 7 (or are lost, if the player left by an edge in step 4, since entering a room
empties the queue).

| event | raised |
|---|---|
| tick | step 2; matches `Every(n)` rules when `tick mod n = 0` |
| GameStart | once, when the state is made, before the first room is entered |
| RoomEntered | when a room is entered (section 9) |
| AllPickupsCollected | when `pickups_left` goes to 0 by a cell change; and on entering a room with none |
| RoomComplete | when CompleteRoom is carried out |
| Landed, FellTooFar, Jumped | section 5 |
| Died | when a death starts |
| TimerExpired(n) | step 1 |
| TileTouched(cell) | step 5, about a cell |
| ActorTouched(actor) | step 6, about an actor |
| VarAtLeast(var,v) | a variable went from below `v` to `v` or more: matches when `old < v <= new` |
| VarAtMost(var,v) | from above `v` to `v` or less: matches when `old > v >= new` |

An event about a cell or an actor is dropped when, by the time it is handled, the cell is no longer the kind it was or
the actor has gone.

## 7 Rules

*Since milestone 1d the rules are written in the rules language (GAMEKIT-LANGUAGE.md) and the simulator runs their compiled bytecode (GAMEKIT-BYTECODE.md) instead of walking the `Rule` data; the meaning below is unchanged. Variables and ability values are 16-bit unsigned words; a counter's start and most are 0 to 65535.*

A rule is an **event**, **conditions** and **actions**. A rule **matches** an event when its event is the same (for
`Every(n)`: the tick event with `tick mod n = 0`, n > 0). For one event the rules are run in this order: the game's rules
(in their order), then the current room's rules, then, for TileTouched, the rules of the cell's tile kind, or for
ActorTouched, of the actor's kind. A matching rule runs: its conditions are tested in order, stopping at the first false
one (so a `Chance` later in the list is drawn only if the earlier ones held); if all hold, its actions run in order, to
the end. There are no loops and no calls. Actions that change the room (CompleteRoom, LoseLife, WinGame, LoseGame, Teleport)
only set a pending outcome (step 8).

**Conditions**: `Var(var, cmp, value)` (cmp is =, !=, <, <=, >, >=); `AbilityOn(a)` (not 0), `AbilityOff(a)`;
`InRoom(n)`; `Chance(n)`; `ExitOpen`, `ExitClosed`; `InState(n)`.

**Actions**: `Set(var, value)`; `Add(var, by)` (negative takes); `AddVar(to, from)`; `SetAbility(a, value)`;
`AbilityFor(a, value, ticks)` (remembers the ability's value if it is not timed already, sets it, and after the ticks puts
the remembered value back; if it is timed already only the ticks are renewed; ignored when 8 are timed); `SetState(n)`
(sets the player state's abilities); `OpenExit`, `CloseExit`; `OpenDoors` (every door cell becomes kind 0);
`ChangeTile(touched | col,row, kind)`; `Collect` (the touched cell becomes kind 0); `RemoveActor` (the touched actor);
`AddActor(kind,x,y)` (at most 16 actors); `Teleport(room,x,y)`; `PlaySound`, `PlayMusic`, `Message`, `FlashBorder` (these
only add to the tick's list of effects for the machine to show); `StartTimer(n, ticks)`, `StopTimer(n)`; `LoseLife`;
`CompleteRoom`; `WinGame`; `LoseGame`.

Every cell change goes through one rule: when a cell goes from a pickup kind to a kind that isn't, `pickups_left` goes down
by 1 and, if it reached 0, AllPickupsCollected is raised; from a non-pickup to a pickup kind it goes up by 1.

## 8 The ready-made rules of a new game

*These are the text of a new game's rules (the designer's Rules panel shows them as language text).*

Game rules, in this order:

1. RoomEntered: set air to 240.
2. Every 10 ticks: add -1 to air.
3. VarAtMost(air, 0): lose a life.
4. AllPickupsCollected: open the exit; play "exit opens".
5. RoomComplete: add air to score (the bonus for time left).
6. FellTooFar: lose a life.
7. VarAtLeast(score, 10000) if lives < 9: add 1 to lives; play "extra life".

Tile kind rules: deadly: TileTouched if invincible is off: lose a life. pickup: TileTouched: Collect, add 100 to score,
play "collect". key: TileTouched: change the cell to kind 0, add 1 to keys, play "collect". exit: TileTouched if the exit is
open: CompleteRoom. Actor kinds (walker, hunter, spike): ActorTouched if invincible is off: lose a life.

Actor kinds' movement is rules too (section 10): Walker (the patrolling enemy) `every 2 ticks: move 1 between its patrol
points`; Hunter (the chaser) `every 3 ticks: walk 1 towards the player`; Spike stays: it has no rule that moves it.

Counters: score (0, max 65535), lives (3, max 9), air (0, max 999), keys (0, max 9).

## 9 Entering a room

`enter_room(n, place)`: the room becomes `n`; the cells are copied from the room; crumbling counters are cleared; the actors
are made from the room's list (position and the two patrol points, direction +1, alive); `exit_open` is false;
`pickups_left` is the number of cells whose kind is a pickup; the player is placed at `place`, or the room's start; mode
ground, jump index 0, air direction 0, slide 0; the leaving flag is cleared; **the queue is emptied**; RoomEntered is
raised, and AllPickupsCollected if `pickups_left` is 0; the queue is handled. Abilities, variables, timers and the player
state are not changed by entering a room (a death or restart-room resets the abilities; air is set by rule 1).

`State::new`: variables at the counters' initial values, abilities at their starts, room 0's cells, the generator
seeded; GameStart is raised and handled; then room 0 is entered at its start; pending outcomes are resolved.

## 10 Actors

An actor kind has: its box `w x h`, whether it is a **lift**, and `rules`. An actor placed has (x,y) its start and (x2,y2)
its other patrol point. An actor also has a **facing** (+1 right, -1 left; it starts as -1 if x2 < x, else +1; an actor
added by a rule faces right) and a patrol **direction** (+1 towards (x2,y2), -1 back to the start). How an actor moves is
not a property of its kind: it is whatever its rules do, so an actor kind with no rule that moves it stands still. The
ready-made behaviours are rules of the new game (section 8).

**When**: in step 6, for each actor in list order that is alive, every rule of its kind whose event is `every n` with
`tick mod n = 0` runs, in the rule table's order, with the actor as the thing the rule is about (so `remove it`, the
actions and the conditions below work on it; a rule that removes it ends its turn). The actors counted are those there
were when the step began; an actor a rule adds waits for the next tick. These rules are not events: they are not queued, and
what they raise (a counter crossing a line, a death) is handled in step 7 and 8 as usual. A rule of an actor kind on another
event (`touched`) can use the same words.

**Conditions** (the actor's own; false when asked outside an actor's rule):

| condition | holds when |
|---|---|
| `it is blocked ahead` | one pixel further along x the way it faces, its box would be outside 0..256 or in a solid cell |
| `there is no floor ahead` | one pixel along, the cell under the box's leading edge, `((facing > 0 ? nx + w - 1 : nx) / 8, (y + h) / 8)`, has `block = none` (cells outside the room are kind 0, so that is no floor too) |
| `the player is within n` | `|px - ax| <= n` and `|py - ay| <= n` (top lefts) |
| `the player is level with it` | `py < ay + h` and `ay < py + 16` |

**Moving** is `move n <heading>` and `walk n <heading>`: `n` pixels (1 to 16), one pixel at a time, a pixel being refused when
a wall or the room's edge is in the way. A refused pixel ends the whole move (and, going forward, turns the actor round).
The steps, with `blocked x` meaning the box at the new x is outside 0..256 or overlaps a solid cell, `blocked y` the same
for y with 0..160, and `no floor` the cell test of `there is no floor ahead` made at the new x:

* `forward`: step along x by the facing; refused (blocked x, or with `walk` also no floor): the facing is reversed and the
  move ends.
* `towards the player` / `away from the player`: `dx = sign(px - ax)`, `dy = sign(py - ay)`, both negated for `away`. The
  actor faces `dx` if it isn't 0. With `walk` only x is moved, one pixel by `dx`, and the move ends if `dx = 0` or the step is
  refused (blocked x or no floor): this is the chaser. With `move` both axes are tried in turn, x first, each refused on
  its own; the move ends if `dx = dy = 0` or neither was made.
* `left`, `right`: face that way and step along x (refused: the move ends; `walk` also refuses no floor). `up`, `down`: step
  along y.
* `between its patrol points` (only `move`): the target is (x2,y2) while the patrol direction is +1, else (x1,y1) (the
  start). A pixel moves x one towards the target's x (sign, so 0 if equal), then y the same; walls and floors don't matter.
  Arrived at the target (both equal), the patrol direction reverses and the move ends. A patrol along a line is horizontal
  when x1 != x2 and vertical when y1 != y2.

`turn round` reverses the facing; `face the player` sets it to `sign(px - ax)` if that isn't 0.

**Lifts.** An actor kind with `lift` set carries the player (the box is the slab: a lift wants a box such as 16 x 4). The
player stands on its top (section 1) and, being a platform, it can be jumped up through and walked through from the side;
only its top holds. Every pixel step of a lift (each axis separately, in the order x then y) does this, with the player's
state taken just before the step:

* if the player is **riding** (mode ground, feet at the lift's top, over some of it): the lift moves one pixel, and the
  player moves the same pixel *if free*. Sideways, a wall or the room's edge leaves the player where it was (the lift goes on
  without it; no edge exit is made). Up or down, if the player's box would be outside the room (y < 0 or y + 16 > 160) or
  overlap a solid cell, the player is **crushed**: a death is pending, as `lose a life` does.
* otherwise, if the player's box did not overlap the lift's box before the step and does after it, the lift **pushes** the
  player one pixel the same way, if free, and crushes it if not. (A player already overlapping, as when it jumps up through
  a lift, is left alone.)

A lift is moved by its rules like any actor (`move 1 between its patrol points` is a lift going up and down or to and fro),
and the other moves above stop at walls, which for a lift is usually what is wanted too.

## 11 What a replay must agree on

Per tick: the room, the player's x, y and mode, every variable, every actor's x, y and alive flag (the tests also compare its facing), all 640 cells, the tick,
the generator, the phase. The reference's `State::digest()` is a hash over exactly these (FNV-1a over 64-bit little-endian
words).

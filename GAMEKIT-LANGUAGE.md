# The game kit's rules language

Rules are how a game gets its character: what finishes a room, whether the player flies, what a power-up does, how an
enemy behaves. They are written in words, one rule to a line (or a few lines), and checked before they are used. The text
is kept in the game's `.lgame` file with its comments. It compiles to a small bytecode (GAMEKIT-BYTECODE.md) that every
machine's release runs, and the designer's Rules panel edits it with colours, completion of names, help when you point at
a word, and the checker's problems on and under the lines.

**The language is always English**, whatever language Limoniter's menus are in, so a game's rules read and compile
the same for everyone. The panel around it is translated (the checker's problems, the help on words, the Add a rule
menu), but the words of the language, the ready-made rules, the default names of a new game's kinds and counters, and
anything written into the rules text stay in English.

## 1 Shape of the text

```
# a comment runs to the end of the line
game
  when a room is entered: set air to 240
  every second: take 1 from air          # rules go under a heading

room "The Cellar"
  when all pickups are collected: open the exit, play the sound "exit opens"

tile "Lemon"
  when touched: player is invincible for 10 seconds, collect it
```

* **Headings** say what the rules below them are about. `game` (also what you get before any heading) applies
  everywhere. `room "Name"`, `tile "Name"` (an item, a power-up, ice: `item` and `power-up` mean the same), `actor "Name"`
  (an enemy: `enemy` means the same) and `state "Name"` (rules that only apply while the player is in that player state;
  each gets the condition `player is "Name"` added). Names are in quotes and must be the game's own; capitals don't matter.
* **A rule** is `when <event> [if <conditions>]: <actions>`, `every <time>: <actions>` or `while <conditions>: <actions>`.
  The actions are separated by commas and may continue on the next lines (indented, by habit).
* **Conditions** after `if` are joined by `and`; all must hold. Rules with conditions that fail simply do nothing.
* Words are lower case by habit, but `When` and `WHEN` read the same. Extra spaces and blank lines don't matter.
* `touched` belongs in a `tile` or `actor` section: it means the player touching that tile or actor. `collect it`,
  `remove it` and `change the cell to` work on the thing that was touched and the checker warns when they are used elsewhere.

## 2 Events

| text | when |
|---|---|
| `when the game starts` | once, as the game begins |
| `when a room is entered` | each time a room is entered |
| `when a room is completed` | the player went through the exit |
| `every 10 ticks`, `every 2 seconds`, `every second`, `every tick` | now and then (50 ticks are a second) |
| `when <counter> reaches 10` | the counter went from below 10 to 10 or more |
| `when <counter> falls to 0` | the counter went from above 0 to 0 or less |
| `when touched` | in a `tile` or `actor` section |
| `when all pickups are collected` | the last pickup went |
| `when the player lands` / `jumps` / `falls too far` / `dies` | |
| `when timer 1 runs out` | timers are numbered 1 to 4 |
| `while <conditions>` | every tick while they hold (the same as `every tick if ...`) |

## 3 Conditions

| text | meaning |
|---|---|
| `fuel is 3`, `is not`, `is at least`, `is at most`, `is above` (`is more than`), `is below` (`is less than`) | a counter against a number (also `=`, `!=`, `>=`, `<=`, `>`, `<`) |
| `player can fly` / `player can't fly` | an ability is on / off |
| `player is invincible` / `player is not invincible` | |
| `player is "Big"` | the player's state |
| `in room "The Cellar"` | the room being played |
| `the exit is open` / `the exit is closed` | |
| `25% chance` or `a chance of 64 in 256` | decided afresh each time it is asked, from the game's seeded generator (so the same on every machine) |

## 4 Actions

| text | does |
|---|---|
| `set air to 240` | counters stay from 0 to their most |
| `add 100 to score`, `take 1 from fuel`, `add air to score` | |
| `player can fly [at speed 3] [for 10 seconds]`, `player can't fly` | abilities: fly, double jump, walk, jump, slow fall, climb; `player is invincible` |
| `player's walk speed is 3 [for 5 seconds]` | abilities as values: fly speed, double jumps, walk speed, jump height (a percent), slow fall speed, climbing, invincibility |
| `player becomes "Big"` | a player state of the game, which sets abilities |
| `open the exit`, `close the exit`, `open the doors` | |
| `change the cell to "Ice"`, `change cell 3,4 to "Solid"` | the first is the touched cell |
| `collect it`, `remove it` | the touched tile goes (and counts as a pickup collected) / the touched actor goes |
| `add a "Bat" at 100,40` | puts an actor in the room (at most 16) |
| `send the player to "Attic" at 16,136` | takes effect after this tick's rules |
| `play the sound "jump"`, `play the music "tune"`, `show "Well done"` | names, and a message of up to 60 letters. A music name is one of the release's songs: its music file's name, or a name in its list of songs (the designer's Releases panel); a name it hasn't does nothing, and the export says so |
| `start timer 1 for 30 seconds`, `stop timer 1` | |
| `flash the border colour 2` | colours 0 to 15 |
| `lose a life`, `complete the room`, `win the game`, `lose the game` | |

A `for 10 seconds` ability goes back to what it was when the time is up (seconds are 50 ticks; `for 90 ticks` also reads).
Numbers are whole, 0 to 65535. A counter's name is written as it is (`fuel`, `air left` if the counter has two words) or
in quotes; a counter named like a word of the language should be quoted.

### Actors that move (an `actor` section)

How an actor moves is written as rules in its kind's section; a kind with no rule that moves it stands still. The new words
belong in an `actor "Name"` section (the checker says so anywhere else) and act on the actor the rule is about: use them with
`every`/`while` (the actor's turn, once a tick it is due) or in any other rule of the section such as `when touched`.

| text | does |
|---|---|
| `move 1 forward`, `walk 1 forward` | along x the way it faces; at a wall or the room's edge it turns round (`walk` also turns where its floor ends) |
| `move 1 towards the player`, `walk 1 towards the player` | `walk` along the floor (x only, stopping at walls and edges: the chaser); `move` any way, along y too |
| `move 1 away from the player`, `walk 1 away from the player` | the same, the other way |
| `move 1 left` / `right` / `up` / `down` | one way; stops at a wall |
| `move 1 between its patrol points` | to and fro between where it is placed and the other end placed with it; walls don't stop it (the lift's way) |
| `turn round`, `face the player` | the way it faces (which `forward` follows) |

| condition | holds when |
|---|---|
| `it is blocked ahead` | a wall or the room's edge is one pixel ahead of it |
| `there is no floor ahead` | nothing to stand on under its front, one pixel ahead |
| `the player is within 40` | the player is no further than 40 pixels across and down |
| `the player is level with it` | the player's box and its own overlap in height |

```
actor "Walker"                      # the ready-made patrol
  every 2 ticks: move 1 between its patrol points
actor "Hunter"                      # the ready-made chaser
  every 3 ticks: walk 1 towards the player
actor "Sentry"                      # a made-up one: walks its floor, and charges when the player is near and level
  every 2 ticks: walk 1 forward
  every 2 ticks if there is no floor ahead: turn round
  every tick if the player is within 60 and the player is level with it: walk 2 towards the player
actor "Lift"                        # a kind ticked "A lift" in the Actors panel: it carries the player standing on it
  every tick: move 1 between its patrol points
```

A pixel at a time: `move 3 forward` is three one-pixel steps, and a step that is refused ends the move, so a rule's cost is
at most its pixels. A lift carries the player standing on its top, and pushes or crushes it as it moves (GAMEKIT-RULES.md
section 10).

## 5 What is checked

The checker reads the whole text and shows every problem, each pointing at the place:

* names: `There's no room called 'Celar'. Did you mean 'Cellar'?`; the same for counters, tile kinds, actor kinds, player
  states; sounds that the game doesn't have are a warning;
* shape: a missing `:`, a quote that isn't closed, an action or event it doesn't know (with a list of what it does),
  numbers that are too big, timers outside 1 to 4, cells outside the room;
* limits when compiling: 64 rules, 4096 bytes of code, 48 different texts of up to 60 letters, 16 counters.

A text with a problem leaves the game's rules as they were until it is mended; warnings don't stop it.

## 6 Whole games' rules

**A key and a door.** A key tile counts keys; the first one opens every door in the room.

```
tile "Key"
  when touched: change the cell to "Empty", add 1 to keys, play the sound "collect"
game
  when keys reaches 1: open the doors, show "The door opens"
tile "Exit"
  when touched if the exit is open: complete the room
```

**A jetpack with fuel.** Add a counter `fuel` in the Counters list (start 40, most 99).

```
game
  when the game starts: player can fly at speed 2
  while player can fly and fuel is above 0: take 1 from fuel
  every 10 ticks if fuel is below 40 and player can't fly: add 1 to fuel
  when fuel falls to 0: player can't fly, show "Out of fuel"
```

**A power-up that makes you invincible for ten seconds.**

```
tile "Lemon"
  when touched: player is invincible for 10 seconds, play the sound "collect", collect it
tile "Deadly"
  when touched if player is not invincible: lose a life
```

**An enemy that waits, then follows.** The enemy starts when the player comes near, and then it follows for good: a counter
`awake` (start 0, most 1) says so.

```
actor "Hunter"
  when touched if player is not invincible: lose a life
  every tick if the player is within 50: set awake to 1
  every 3 ticks if awake is 1: walk 1 towards the player
game
  when a room is entered: set awake to 0
```

**Ice.** Ice is a tile kind with "slippery" ticked in the Tiles panel; its rules say what else happens.

```
tile "Ice"
  when touched if 20% chance: play the sound "crack"
```

## 7 How it fits together

`lang.rs` reads the text (`parse`, `read`) into the kit's rules (`rules.rs`: `Event`, `Cond`, `Action`) and writes rules back
as text (`print`); `bytecode.rs` compiles them; `sim.rs` raises events and `run_code` interprets the bytecode. A game saved
before the language existed has no text, so the designer writes it out from the rules it has. The ready-made rules of a new
game (GAMEKIT-RULES.md section 8) are in the text of every new game. The enemies' movements (patrol, chase,
still) are ready-made rules in the actor kinds' sections (above); an old game file's `ai`, `speed` and `period` are turned
into those rules when it is read. The floors' (conveyor, crumbling, slippery) are still properties of the tile kinds set in
the Tiles panel and run by the simulator's movement code: the rules language reacts to them (touching) but doesn't yet
define them.

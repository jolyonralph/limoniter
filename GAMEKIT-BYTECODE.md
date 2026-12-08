# The game kit's rules bytecode

What the rules language (GAMEKIT-LANGUAGE.md) compiles to, and what each machine's interpreter runs. The Rust reference is
`src/gamekit/bytecode.rs` (the compiler and the opcode table) and `run_code` in `src/gamekit/sim.rs` (the interpreter); the
Z80 and 6502 interpreters are written from this document alone. Everything about *when* rules run (the event queue, the
order of a tick) is in GAMEKIT-RULES.md sections 5 to 9 and is not repeated; this document says what a rule *is* and what
each instruction does.

## 1 Numbers

A **word** is an unsigned 16-bit number, 0 to 65535, stored low byte first. Everything on the stack is a word. A boolean is
a word: 0 is false, anything else true; comparisons give exactly 0 or 1.

* `ADD` saturates at 65535; `SUB` saturates at 0. No other arithmetic exists.
* Comparisons are unsigned.
* Coordinates (the x and y of `ACTOR` and `TELEPORT`) are the same words read as **signed 16-bit** (two's complement).
* A variable (a counter) holds a word between 0 and its **most**, a game constant of at most 65535. Storing clamps to the
  most (see `SETV`).
* Ability values are words too (0 off).

## 2 What the machine holds

| thing | size | notes |
|---|---|---|
| variables | up to 16 words | numbers 0..15; 0 score, 1 lives, 2 air, 3 keys; the game's table gives each its start and most |
| abilities | 7 words | numbers: 0 fly, 1 double jump, 2 invincible, 3 walk speed, 4 jump height, 5 slow fall, 6 climb |
| timers | 4 words | ticks left; 0 is stopped |
| timed abilities | up to 8 entries | (ability number, the value it had, ticks left) |
| player state | 1 byte | 0 at the start |
| random generator | 1 word | seeded from the game's seed (never 0) |
| exit flag | 1 bit | open or closed |
| the room | 1 byte | the number of the room being played |
| the stack | at most 4 words | the compiler never exceeds it |

## 3 The program

A program is built by the compiler and written by `Program::to_bytes` (little-endian):

```
byte    rule count R (0..64)
R x 8   rule table rows (below)
word    code length (0..4096)
bytes   the code
byte    string count S (0..48)
S x     one length byte (0..60), then that many bytes of text
byte    state count (0..)
        per state: byte n, then n x (ability byte, value word)
```

**A rule table row** is 8 bytes: `scope`, `scope id`, `event`, `arg a` (byte), `arg b` (word), `code` (word: the offset of
the rule's code from the start of the code).

| scope | meaning | scope id |
|---|---|---|
| 0 | the game's rules | 0 |
| 1 | a room's | the room number |
| 2 | a tile kind's | the tile kind number |
| 3 | an actor kind's | the actor kind number |

The table is **ordered**: all scope 0 rows, then scope 1 by room, then scope 2 by tile kind, then scope 3 by actor kind, each
in the order written. Running rules for an event means walking the table from the top in this order.

**Events** (the row's `event`, `arg a`, `arg b`):

| n | event | arg a | arg b | matches when |
|---|---|---|---|---|
| 0 | game start | | | the machine raises GameStart |
| 1 | room entered | | | RoomEntered |
| 2 | room complete | | | RoomComplete |
| 3 | every | | n > 0 | the tick event, and the tick number is a multiple of n |
| 4 | variable at least | variable | v | a variable `a` went from below `v` to `v` or more: old < v <= new |
| 5 | variable at most | variable | v | from above `v` to `v` or less: old > v >= new |
| 6 | tile touched | | | TileTouched |
| 7 | actor touched | | | ActorTouched |
| 8 | all pickups | | | AllPickupsCollected |
| 9 | landed | | | Landed |
| 10 | fell too far | | | FellTooFar |
| 11 | jumped | | | Jumped |
| 12 | died | | | Died |
| 13 | timer | timer 0..3 | | TimerExpired(a) |

A scope 3 row whose event is 3 (every) is not matched by the tick event: it is the actor kinds' own rule, run in step 6 for each
live actor of that kind (GAMEKIT-RULES.md section 10), with the actor as the event's actor.

**Which rows are considered** for a raised event: scope 0 always; scope 1 when the scope id is the current room; scope 2
when the event is about a cell and the id is that cell's kind; scope 3 when the event is about an actor and the id is that
actor's kind. A considered row **matches** per the table; then its code runs from its offset. The event
queue, the dropping of events about cells that changed or actors that left, and the limits on how many events a tick
handles are in GAMEKIT-RULES.md. A tile kind with no scope 2 / event 6 row need not be tested for touching at all.

## 4 The code

A rule's code is: its conditions, then its actions, then `END`. A condition is instructions that leave one word on the stack
followed by `REQ`, which pops it and **ends the rule if it was 0** (so conditions are tried in order, and `RND` in a later
one is drawn only if the earlier ones held). Between instructions the stack is empty. There are no jumps, so a rule's cost is
at most the sum of its instructions: that is the whole timing guarantee.

Operands follow the opcode byte directly. "pop b, pop a" means b is on top.

| op | name | operands | pops | pushes | cost | effect |
|---|---|---|---|---|---|---|
| 00 | END | | | | 1 | the rule is finished |
| 01 | PUSH8 | n | | 1 | 1 | push n (0..255) |
| 02 | PUSH16 | lo hi | | 1 | 1 | push the word |
| 03 | VAR | v | | 1 | 1 | push variable v |
| 04 | ABIL | a | | 1 | 1 | push ability a |
| 05 | ROOM | | | 1 | 1 | push the current room number |
| 06 | PSTATE | | | 1 | 1 | push the player state |
| 07 | EXIT | | | 1 | 1 | push 1 if the exit is open, else 0 |
| 08 | RND | | | 1 | 1 | draw a random byte (section 5) and push it |
| 09 | BLOCKED | | | 1 | 2 | the actor of the event: push 1 if its box one pixel along x the way it faces is outside the room or in a solid cell, else 0 (0 when the event has no actor) |
| 0A | NOFLOOR | | | 1 | 2 | the actor: push 1 if one pixel along, the cell under the box's leading edge has nothing to stand on |
| 0B | NEAR | n | | 1 | 1 | the actor: push 1 if the player's top left is within n pixels across and down of its |
| 0C | LEVEL | | | 1 | 1 | the actor: push 1 if the player's box and its box overlap in height |
| 10 | EQ | | 2 | 1 | 1 | push a = b |
| 11 | NE | | 2 | 1 | 1 | push a != b |
| 12 | LT | | 2 | 1 | 1 | a < b |
| 13 | LE | | 2 | 1 | 1 | a <= b |
| 14 | GT | | 2 | 1 | 1 | a > b |
| 15 | GE | | 2 | 1 | 1 | a >= b |
| 18 | ADD | | 2 | 1 | 1 | push min(a + b, 65535) |
| 19 | SUB | | 2 | 1 | 1 | push max(a - b, 0) |
| 20 | REQ | | 1 | | 1 | pop x; if x = 0 the rule ends here |
| 30 | SETV | v | 1 | | 2 | pop x; set variable v to min(x, most(v)); if it changed from `old` to `new`, raise the crossing event for (v, old, new) (VarAtLeast / VarAtMost rows are matched by section 3) |
| 31 | SETA | a | 1 | | 1 | pop x; ability a := x |
| 32 | TIMEDA | a | 2 | | 2 | pop ticks, pop x; if ability a is already timed, only its ticks become `ticks`; else if fewer than 8 are timed, remember (a, its value now, ticks); else do nothing at all. Then ability a := x. Each tick every timed ability's ticks go down by 1 and at 0 the remembered value goes back |
| 33 | STATE | n | | | 2 | if state n exists: player state := n, and each (ability, value) of state n is stored as SETA would; else nothing |
| 34 | EXITOPEN | | | | 1 | exit flag := open |
| 35 | EXITSHUT | | | | 1 | exit flag := closed |
| 36 | DOORS | | | | 3 | every cell of the room whose kind is a door becomes kind 0 (by the cell-change rule below) |
| 37 | TILE | k | | | 2 | if the event is about a cell: that cell becomes kind k |
| 38 | TILEAT | col row k | | | 2 | if col < 32 and row < 20: that cell becomes kind k |
| 39 | COLLECT | | | | 2 | if the event is about a cell: it becomes kind 0 |
| 3A | REMOVE | | | | 1 | if the event is about an actor: it is removed (not alive) |
| 3B | ACTOR | k | 2 | | 2 | pop y, pop x (signed); if kind k exists and fewer than 16 actors: add an actor of kind k at (x, y), its patrol points the same place, direction +1 |
| 3C | TELEPORT | room | 2 | | 1 | pop y, pop x (signed); if the room exists: the move to (room, x, y) is pending (resolved after the tick's rules) |
| 3D | MOVE | n mode | | | 3 | the actor: n pixels, one at a time (GAMEKIT-RULES.md section 10). `mode` bits 0 to 2 are the heading (0 forward, 1 towards the player, 2 away from the player, 3 left, 4 right, 5 up, 6 down, 7 between its patrol points), bit 3 is walking (along a floor). Nothing if the event has no actor |
| 3E | TURN | | | | 1 | the actor's facing is reversed |
| 3F | FACE | | | | 1 | the actor faces the player along x (unchanged if level with it) |
| 40 | SOUND | s | | | 1 | tell the machine to play sound string s |
| 41 | MUSIC | s | | | 1 | the same for music |
| 42 | MSG | s | | | 1 | show message string s |
| 43 | BORDER | c | | | 1 | flash the border colour c |
| 44 | TSTART | t | 1 | | 1 | pop ticks; timer t := ticks (0 stops it, and it raises nothing) |
| 45 | TSTOP | t | | | 1 | timer t := 0 |
| 50 | DIE | | | | 1 | a death is pending |
| 51 | DONE | | | | 1 | the room is complete (pending) |
| 52 | WIN | | | | 1 | the game is won (pending) |
| 53 | LOSE | | | | 1 | the game is lost (pending) |

Cost class: **1** a few instructions of 8-bit code; **2** a short fixed sequence or a table lookup; **3** touches every cell
of the room (640 reads), or moves an actor a pixel at a time (each pixel a box test against cells). An opcode that is not in the table ends the rule (the reference does so; a machine may do anything,
as the compiler never writes one).

**The cell-change rule** (all of TILE, TILEAT, COLLECT, DOORS): when a cell goes from a pickup kind to a kind that isn't, the
room's `pickups_left` goes down by 1 and if it reached 0 AllPickupsCollected is raised; from a non-pickup to a pickup kind it
goes up by 1. A kind number that is not a kind of the game is ignored.

**What the compiler writes**, so an interpreter can rely on it:

* `Var(v, cmp, n)` : `VAR v, PUSH n, cmp, REQ`. A negative n is replaced by a constant (a variable is never below 0).
* `AbilityOn(a)` : `ABIL a, REQ`. `AbilityOff(a)` : `ABIL a, PUSH8 0, EQ, REQ`.
* `InRoom(r)` : `ROOM, PUSH r, EQ, REQ`. `InState(s)` : `PSTATE, PUSH s, EQ, REQ`.
* `Chance(n)` : `RND, PUSH n, LT, REQ` (so n of 256).
* `ExitOpen` : `EXIT, REQ`. `ExitClosed` : `EXIT, PUSH8 0, EQ, REQ`.
* `Set(v, n)` : `PUSH n, SETV v`. `Add(v, +n)` : `VAR v, PUSH n, ADD, SETV v`. `Add(v, -n)` uses `SUB`.
  `AddVar(to, from)` : `VAR to, VAR from, ADD, SETV to`.
* `AbilityFor(a, x, t)` : `PUSH x, PUSH t, TIMEDA a`.
* `AddActor(k, x, y)` : `PUSH x, PUSH y, ACTOR k`. `Teleport(r, x, y)` : `PUSH x, PUSH y, TELEPORT r`.
* `StartTimer(t, n)` : `PUSH n, TSTART t`.
* `BlockedAhead` : `BLOCKED, REQ`. `NoFloorAhead` : `NOFLOOR, REQ`. `PlayerWithin(n)` : `NEAR n, REQ`. `PlayerLevel` : `LEVEL, REQ`.
* `Move { by, heading, floor }` : `MOVE by, (heading number | 8 if floor)`. `TurnRound` : `TURN`. `FacePlayer` : `FACE`.

PUSH8 is used for values up to 255, PUSH16 above.

## 5 The random generator

One 16-bit word `x`, never 0, set at the game's start from its seed. Drawing:

```
x = x xor (x << 7)      ; 16-bit, the bits shifted out are lost
x = x xor (x >> 9)
x = x xor (x << 8)
result = x >> 8         ; the high byte, 0..255
```

and `x` stays as it is. (This is Marsaglia's 16-bit xorshift with the triple 7, 9, 8; the period is 65535.) The random draws
for a replay therefore depend on the order rules run in, which is fixed. Nothing else draws numbers.

## 6 Limits

| thing | most |
|---|---|
| rules in a game | 64 |
| bytes of code | 4096 (so every code offset fits in a word) |
| distinct sound / music / message texts | 48, each at most 60 bytes |
| variables | 16 |
| timers | 4 |
| timed abilities at once | 8 |
| stack | 4 words |
| actors in a room | 16 |
| events handled in a tick | 32 |

The designer shows each against its use ("What the 8-bit machines allow"), and the compiler refuses a game that goes over,
saying which rule and what.

## 7 An example

```
when all pickups are collected: open the exit, play the sound "exit opens"
when fuel reaches 300 if fuel is below 500 and player can fly: take 2 from fuel, set air to 1000
```

compiles (strings: 0 = "exit opens") to the table

```
scope event a  b    code
0     8     0  0    0
0     4     4  300  4
```

and the code (hex)

```
34 40 00 00                         ; EXITOPEN, SOUND 0, END
03 04 02 F4 01 12 20                ; VAR 4, PUSH16 500, LT, REQ
04 00 20                            ; ABIL 0 (fly), REQ
03 04 01 02 19 30 04                ; VAR 4, PUSH8 2, SUB, SETV 4
02 E8 03 30 02 00                   ; PUSH16 1000, SETV 2 (air), END
```

`Program::listing()` prints this in words (the designer's "Show the compiled rules").

## 8 Writing an interpreter

For each raised event, for each row in table order, decide whether it is considered and matches (section 3), and run its
code with a stack of four words and the event's cell or actor (if any) at hand. Keep the pending outcomes (die, done, win,
lose, teleport) and the effects (sounds, music, messages, borders) for the machine to act on after the rules, as
GAMEKIT-RULES.md describes. An interpreter is a loop over a byte, a dispatch on 48 opcodes and a four-word stack: about
400 bytes of Z80 (and the actor words, the box tests and the lift code, about 1,100 more).

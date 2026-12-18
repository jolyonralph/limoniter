# 15. A small whole game

[‹ Speed](14-speed.md) · [Contents](README.md) · [Releasing ›](16-releasing.md)

**Duck Row** is a fairground shooting gallery: three rows of ducks, a gun, and half a minute. It's all in [`examples/ch15_game.asm`](examples/ch15_game.asm), and **File › New as › Atari 2600 game (6502, How To Code)** gives you it in one file, to make something else of.

![Duck Row: a score, three rows of ducks, the gun, and the time](images/ch15_game.png)

Press F9. RESET (Enter) starts it; left and right move the gun, and the button (Space) shoots. The far row is worth 30 a duck, the middle 20, the near one 10. Clear a row and it comes back, with a bonus. Left difficulty at A makes every row fast.

There's nothing in it that isn't in the chapters before. This one is about how they go together.

## What draws what

The first thing to decide, always. There are 192 lines, and each part of them can use the five objects as it likes:

| Lines | | Made of |
|---|---|---|
| 12 | the score | both players, three copies each ([chapter 8](08-the-six-digit-score.md)) |
| 3 × 40 | the ducks, with the shot among them | player 1, up to three copies ([chapter 7](07-players-missiles-and-the-ball.md)); missile 0 |
| 60 | the gun, the ground, the time left | player 0; the background; the playfield, mirrored |

So player 1 is half the score and then nine ducks, and player 0 is the other half and then the gun. The shot is missile 0, which is player 0's, so it doesn't change `NUSIZ1` or the ducks' colour.

## Three ducks, or two, or one

A row is one byte, a bit for each duck. Each is 32 pixels from the next, which is `NUSIZ`'s "medium". And every set of them is something `NUSIZ` can draw, if the first copy is moved along when the left-hand duck has gone:

```asm
Sizes:                                  ; NUSIZ1 for each set of ducks
        .byte   0,0,0,2,0,4,2,6         ; 2 is two copies 32 apart, 4 two copies 64 apart, 6 three 32 apart
Alongs:                                 ; and how far along its first duck is
        .byte   0,64,32,32,0,0,0,0
```

Eight values, two tables, and no code for any special case. (Set 0 never happens: an empty row is filled at once.)

## The ducks' kernel

Two-line, as [chapter 5](05-the-kernel.md)'s, and it only just needs to be: in each pair, the shot's on the first line, and the ducks' shape on the second.

Each row begins with four lines that put the ducks in their place, as the zones did in [chapter 14](14-speed.md). The shot can be among those lines too, so the count of pairs goes on by two for them. And there's a trap: `HMOVE` moves *everything*, every time. The shot was placed in the blank, and its `HMM0` still holds how far it moved. So the blank ends with an `HMCLR`, and each row does the same, 24 cycles and more after its `HMOVE`.

## Who was hit?

The TIA knows that missile 0 touched player 1, but not which copy, nor which row. The row is easy: the kernel saves `CXM0P` after each one, and clears the latches.

```asm
        lda     CXM0P                   ; what the shot touched in this row alone
        sta     Hit,y
        sta     CXCLR
```

Which duck is a division: how far the shot is along the row, over 32, in five `LSR`s.

## The game's two states

`Playing` is 1 or 0. When it's 0 the ducks still go by, the score stays, and the gun isn't drawn. That's the title screen and the "game over" in one, as it was in most arcades. RESET starts a game from either, and so does the button when it's over.

A new game puts back everything a game changes. It's easy to miss one, and the bug only shows in the second game. Play two.

## Time

The bar is 16 blocks of mirrored playfield, and loses one every two seconds: 120 frames on NTSC, and 100 on PAL, so the game's the same length on both. Nothing else is different, so the ducks are a little slower on PAL. A bigger game would give its speeds fractions.

## How it's tested

The tests play it. The gun goes from side to side with the button held down, and on every frame of a whole game the test reads the score's digits off the picture and counts the ducks in each row. It checks that the duck that went was where the shot was, that the score is what the ducks were worth, that the game ends when its 32 seconds are up, and that the button starts another. Every frame is 262 lines throughout.

## What to do with it

- A title: [chapter 8](08-the-six-digit-score.md)'s loop draws any 48-pixel picture.
- Ducks that duck: a second shape, on the frames when the shot is near.
- Two players, taking turns: the right difficulty switch is free.
- A tune at the start ([chapter 10](10-sound.md)). Effects need both channels only during the game.
- A bonus duck, crossing faster, worth more.

[‹ Speed](14-speed.md) · [Contents](README.md) · [Releasing ›](16-releasing.md)

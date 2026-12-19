# 18. Speed

[‹ The Electron](17-the-electron.md) · [Contents](README.md) · [A small whole game ›](19-a-small-whole-game.md)

A frame is 40,000 cycles on a BBC Micro. That's perhaps 12,000 instructions, and it goes quickly: clearing a mode 5 screen the obvious way takes almost three of them.

## What things cost

| | Cycles | |
|---|---|---|
| `LDA #n` | 2 | |
| `LDA zp` | 3 | zero page |
| `LDA addr` | 4 | anywhere else |
| `LDA addr,X` | 4 | and 1 more if it crosses a page |
| `LDA (zp),Y` | 5 | and 1 more if it crosses a page |
| `STA addr,X` | 5 | always |
| `STA (zp),Y` | 6 | always |
| `INX`, `CLC`, `ASL A` | 2 | |
| `INC zp` | 5 | |
| a branch | 2 | 3 if it's taken, 4 if that crosses a page |
| `JSR` and its `RTS` | 12 | |

So: **variables in zero page**, the ones in inner loops first. And count in X or Y, which is 2, and not in memory.

On the Electron the same numbers are a guide to which is better, not to how long it takes. Every byte fetched from RAM is another wait, including the bytes of the instruction. Short instructions gain most there.

## Unrolling

Here's the obvious way to fill memory:

```asm
.byte
  STA (addr),Y                  \ 6
  INY                           \ 2
  BNE byte                      \ 3
```

Eleven cycles a byte, and only six of them do the job. The rest is counting. So do more for each count:

```asm
.across
FOR page, 0, 39
  STA screen + page * 256,X     \ 5
NEXT
  INX : BNE across              \ 5, shared by forty
```

That's forty `STA`s, one for each page of the screen. They take 120 bytes, the assembler writes them for you, and each byte costs a little over five.

`ch18_speed.asm` does each twelve times and prints how many hundredths of a second they took. Run it on the BBC Micro, and then choose the Electron in the panel and run it again.

That's the first thing to do to any inner loop that's too slow. The second is to ask whether it needs doing at all.

## Tables

Anything you'd calculate can be looked up, if there's memory for it. A row's address, a bit's mask, a sine, a square. The assembler has real numbers, so a table's three lines:

```asm
.sine
FOR n, 0, 255
  EQUB INT(128 + 127 * SIN(n * PI / 128))
NEXT
```

**Put a table you read in a fast loop at the start of a page** (`ALIGN 256`). Then no index can cross one, and the extra cycle never happens.

Two-byte tables are better as two tables, one of low halves and one of high, as in [chapter 5](05-the-screens-memory.md). You can use the same index for both without doubling it.

## Multiplying

The 6502 can't. By a fixed number, shift and add: times 5 is times 4, plus itself. By anything else, up to 8 bits, there's an old trick with a table of quarter squares:

    a × b = (a + b)² ÷ 4 − (a − b)² ÷ 4

Two look-ups and a subtraction. It takes a page or two of tables, and about 40 cycles.

## Code that changes itself

Your program's in RAM, so it can write to its own instructions. `STA (zp),Y` is 6 cycles and needs Y. `STA &5800` is 4, and if the two bytes of the address are put there by your program, it goes wherever you like:

```asm
  LDA row_lo,X : STA there + 1
  LDA row_hi,X : STA there + 2
  ...
.there
  STA &FFFF                     \ never really &FFFF
```

It's ordinary practice on these machines. It doesn't work in a ROM. Put an obvious address in the instruction, like that one, so that whoever reads it knows it isn't meant.

## Where the time goes

Guessing is always wrong. Measure, with a band of colour ([chapter 8](08-moving-things.md)) or a timer ([chapter 12](12-interrupts-and-timers.md)), and fix the biggest thing. In most games it's drawing. Then:

- **Don't draw what hasn't changed.** The score changes once a second, not fifty times.
- **Spread it out.** Move the player every frame, and each monster every other frame, half of them on each.
- **Do it before the game starts.** Shifted copies of sprites, tables, anything.
- **Don't use `OSWRCH` in the middle of a game.** It's a wonderful call, and takes hundreds of cycles.
- **Keep the worst frame in mind**, not the average one. Four things hit at once, the score changes and a sound starts. That's the one that has to fit.

When everything fits with a quarter to spare on the BBC Micro, see what the Electron makes of it.

[‹ The Electron](17-the-electron.md) · [Contents](README.md) · [A small whole game ›](19-a-small-whole-game.md)

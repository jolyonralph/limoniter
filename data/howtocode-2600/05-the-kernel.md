# 5. The kernel

[‹ The frame and the startup](04-the-frame-and-the-startup.md) · [Contents](README.md) · [The playfield ›](06-the-playfield.md)

The kernel is the code that runs while the picture is drawn. It has one job: to have the right values in the TIA's registers when the beam gets to them. This chapter is about when that is.

## A line

A line is **228 colour clocks**, which is **76 cycles**. The first 68 clocks are the **horizontal blank**, while the beam flies back to the left. Then come the 160 pixels.

| Cycles | Beam |
|---|---|
| 0 to 22⅔ | the blank: nothing is seen |
| 22⅔ to 76 | the 160 pixels, 3 a cycle |

So there are 22 cycles to get a line ready before its first pixel, and 53 more while it's drawn.

## WSYNC

A write to `WSYNC` stops the processor dead. It carries on at cycle 0 of the next line. It's how a kernel keeps in step: do something, then wait for the line to end.

```asm
Line:
        sta     WSYNC
        ; here the cycle is 0
```

Two things about it. First, **don't let the `STA WSYNC` end after cycle 76**, or it waits for the end of the line after, and every line of the picture becomes two. With an ordinary loop:

```asm
Line:
        sta     WSYNC                   ; 0
        ...                             ; the work, n cycles
        dex                             ; n + 2
        bne     Line                    ; n + 5 when it's taken
                                        ; and the STA WSYNC takes 3: n + 8
```

The work can be 68 cycles at most. Second, the time it wastes is time you could use. The tightest kernels have no `WSYNC` at all: their loops take exactly 76 cycles.

## Counting

Every instruction's time is in the 6502's tables. These are most of what a kernel is made of:

| | Cycles |
|---|---|
| `LDA #n`, and `INX`, `DEY`, `TAX`, `CLC`, `NOP`, `LSR` | 2 |
| `LDA zp`, `STA zp` (so every write to the TIA) | 3 |
| `LDA table,X`, `LDA table,Y` | 4, or 5 if it crosses a page |
| `LDA (zp),Y` | 5, or 6 if it crosses a page |
| `STA table,X` | 5 |
| `INC zp`, `DEC zp` | 5 |
| a branch | 2 not taken, 3 taken, 4 taken into another page |
| `JSR`, `RTS` | 6 each |

Write the running total beside each line, as the examples do: the number is the cycle the instruction *ends* on. Limoniter can show each instruction's cycles beside it ([chapter 2](02-working-with-limoniter.md)), and the built-in 2600 shows the beam's when it's stopped.

## Where a write shows

A colour written by an `STA` that ends on **cycle c shows from pixel 3c − 68**. Anything up to cycle 22 is before the first pixel. That one formula places everything, and [`examples/ch05_cycles.asm`](examples/ch05_cycles.asm) is a picture of it. The only thing it ever writes is the background's colour:

```asm
        lda     #RED                    ; 25
        sta     COLUBK                  ; 28: pixel 16
        lda     #ORANGE
        sta     COLUBK                  ; 33: pixel 31
        lda     #YELLOW
        sta     COLUBK                  ; 38: pixel 46
```

`LDA #` and `STA` are 5 cycles, so each stripe is 15 pixels wide.

![Seven stripes 15 pixels wide, and a staircase](images/ch05_cycles.png)

The staircase below is a loop that takes 5 cycles a time round, run 2 to 7 times before the colour changes. It's a delay, and each time round is worth 15 pixels. Remember it: it's how sprites are put in place ([chapter 7](07-players-missiles-and-the-ball.md)).

The TIA's other registers are a pixel or two sooner or later than this, and the playfield's are read 4 pixels at a time ([chapter 6](06-the-playfield.md)). The answer is nearly always to write well before, in the blank.

## Which line is it?

Most kernels keep the line's number in X or Y. A sprite at line `Top`, `HEIGHT` lines tall, is drawn like this:

```asm
        tya                             ; Y is the line
        sec
        sbc     Top                     ; how far down the sprite it is
        cmp     #HEIGHT                 ; off the top is a big number, so one test does for both ends
        bcs     Nothing
        tax
        lda     Shape,x
        bcc     Draw                    ; always: the carry's still clear
Nothing:
        lda     #0
Draw:
        sta     WSYNC
        sta     GRP0
```

Subtracting makes a line above the sprite 200-odd, not -5, so a single unsigned `CMP` covers above and below. The sum is done on the line before, and `GRP0` is written at cycle 3, long before the beam could meet it.

That's 23 cycles for a sprite, more or less. Two fit on a line, with a playfield's colours. Two sprites, two missiles, a ball and a playfield that changes do not.

## Two-line kernels

So most games do the work over two lines: **152 cycles** for a pair, some registers written on the first and some on the second. It costs detail (every row of a sprite is two lines tall), which is why so many 2600 games look as they do. Nobody minds.

[`examples/ch05_two_line.asm`](examples/ch05_two_line.asm) moves two players up and down. `GRP0` is written on the first line of each pair and `GRP1` on the second:

```asm
Pairs:
        sta     WSYNC                   ; the first line of the pair
        sta     GRP0                    ; 3: before the line is seen
        ...                             ; work out player 1
        sta     WSYNC                   ; the second line
        sta     GRP1                    ; 3
        ...                             ; work out player 0, for the next pair
```

At most 33 of each line's 76 cycles are used, so there's room for a playfield and a missile.

![Two players between two walls](images/ch05_two_line.png)

## Vertical delay

There's a catch: a sprite drawn in pairs can only start on every other line, so it moves in jerks of 2. The TIA has an answer. Each player has **two** shape registers: a new one, which `GRP0` writes, and an old one. **Writing `GRP1` copies player 0's new shape to its old one**, and writing `GRP0` copies player 1's. `VDELP0` says which is shown: 0 the new, 1 the old.

In a two-line kernel, that's a delay of exactly a line. Player 0's shape, written on the first line of the pair, is shown from the second, when `GRP1` is written. So:

```asm
        lda     Y0
        lsr                             ; which pair: Y / 2
        sta     Pair0
        lda     #0
        rol                             ; and the bit left over
        sta     VDELP0
```

and the sprite is on any line you like. The ball has the same (`VDELBL`, its old one copied when `GRP1` is written). Missiles don't.

Player 1 is written on the second line already, so the example takes 1 from its place first.

When you clear the players at the bottom of the picture, write `GRP0`, `GRP1`, then `GRP0` again. With vertical delay on, each has an old shape waiting.

## Ending it

The kernel must stop at exactly its last line. The examples' rule is that a kernel does 192 `STA WSYNC`s and returns straight after the last one. And it leaves everything off: a playfield or sprite left on is drawn down the overscan, where most TVs don't show it, and some do.

[‹ The frame and the startup](04-the-frame-and-the-startup.md) · [Contents](README.md) · [The playfield ›](06-the-playfield.md)

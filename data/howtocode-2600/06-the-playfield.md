# 6. The playfield

[‹ The kernel](05-the-kernel.md) · [Contents](README.md) · [Players, missiles and the ball ›](07-players-missiles-and-the-ball.md)

The playfield is for walls, floors, castles and big letters. It's **40 blocks** across, each 4 pixels wide, in one colour (`COLUPF`) over the background (`COLUBK`).

## Twenty bits, in a strange order

Three registers hold **half a line**, 20 bits:

| Register | Blocks | Its bits, left to right |
|---|---|---|
| `PF0` | 0 to 3 | 4, 5, 6, 7 (bits 0 to 3 aren't used) |
| `PF1` | 4 to 11 | 7, 6, 5, 4, 3, 2, 1, 0 |
| `PF2` | 12 to 19 | 0, 1, 2, 3, 4, 5, 6, 7 |

`PF0` and `PF2` are backwards and `PF1` isn't. It made the chip smaller. You'll get it wrong now and then for ever, so let a tool do it (**Retro › Atari 2600 › Sprites and playfield**), or draw the picture beside the bytes, as the examples do.

The right half is the same 20 bits again. Bit 0 of `CTRLPF` says how: **0 repeats** them in the same order, and **1 mirrors** them. Repeated or mirrored, half a screen is all the TIA can hold.

The TIA keeps its registers until they're written, so a playfield that doesn't change costs nothing. One that changes every 8 lines costs something on one line in 8.

## A picture

[`examples/ch06_playfield.asm`](examples/ch06_playfield.asm) is 24 rows of 8 lines, mirrored, with the sky's colour changing on each row.

![A castle against a sunset](images/ch06_playfield.png)

The timing that matters is the start of a row. The new colour and `PF0` must be in before pixel 0, which is cycle 22; `PF1` is drawn from cycle 28 and `PF2` from 38. The kernel loads the first two on the line before, and stores them at once:

```asm
Row:
        lda     Sky,x
        ldy     Left0,x
        sta     WSYNC                   ; the first line of the row
        sta     COLUBK                  ; 3
        sty     PF0                     ; 6
        lda     Left1,x
        sta     PF1                     ; 13
        lda     Left2,x
        sta     PF2                     ; 20
```

Here they'd all have made it without the trick. With a sprite or two to look after they wouldn't.

## Two different halves

To have a right half of its own, a line must be written twice: the left half's bytes before they're drawn, then the right half's, **after the left copy of that register has been drawn and before the right one starts**. These are the cycles, from Andrew Towers's notes on the TIA:

| | Left copy drawn | Right copy drawn (repeated) | So write the right half's between |
|---|---|---|---|
| `PF0` | 22⅔ to 28 | 49⅓ to 54⅔ | 28 and 49 |
| `PF1` | 28 to 38⅔ | 54⅔ to 65⅓ | 39 and 54 |
| `PF2` | 38⅔ to 49⅓ | 65⅓ to 76 | 50 and 65 |

[`examples/ch06_asymmetric.asm`](examples/ch06_asymmetric.asm) does it with a table for each of the six:

```asm
        lda     Right0,y
        sta     PF0                     ; 34: after 28, before 49
        nop                             ; 36
        lda     Right1,y
        sta     PF1                     ; 43: after 39, before 55
        nop                             ; 45
        lda     Right2,y
        sta     PF2                     ; 52: after 49, before 65
```

![HOW TO CODE, ATARI 2600, in playfield blocks](images/ch06_asymmetric.png)

(Mirrored, the right half runs `PF2`, `PF1`, `PF0`, and `PF2`'s two copies are side by side from 38⅔ to 60. The second has to be written at cycle 49 almost exactly. Use repeat if you can.)

The whole line takes 57 cycles, and it has to be done on *every* line, even when nothing changes. That's the price: there's little left for sprites. Games with scrolling landscapes and big maps pay it; most stay symmetrical, and put the sprites where nobody notices.

The six tables must each be inside a page. `LDA table,Y` takes an extra cycle when it crosses one, and then the writes move ([chapter 14](14-speed.md)).

## The other bits of CTRLPF

| Bit | |
|---|---|
| 0 | 1: the right half mirrors the left |
| 1 | 1: **score** mode: the left half is player 0's colour, the right half player 1's |
| 2 | 1: the playfield and ball are in front of the players and missiles |
| 4, 5 | the ball's width: 1, 2, 4 or 8 pixels |

Score mode was for exactly that: two scores in big playfield digits, one in each player's colour. Bit 2 is for sprites that go behind things. It can be changed part of the way down the picture, as everything can.

[‹ The kernel](05-the-kernel.md) · [Contents](README.md) · [Players, missiles and the ball ›](07-players-missiles-and-the-ball.md)

# 5. The screen's memory

[‹ The MOS](04-the-mos.md) · [Contents](README.md) · [The 6845 and the video ULA ›](06-the-6845-and-the-video-ula.md)

`OSWRCH` is fine for a score. For anything that moves, you'll write to the screen's memory yourself. This chapter is where each point is.

## The modes

| Mode | Points | Colours | Text | Size | A row of characters |
|---|---|---|---|---|---|
| 0 | 640 × 256 | 2 | 80 × 32 | 20K | 640 bytes |
| 1 | 320 × 256 | 4 | 40 × 32 | 20K | 640 |
| 2 | 160 × 256 | 16 | 20 × 32 | 20K | 640 |
| 3 | text only | 2 | 80 × 25 | 16K | 640 |
| 4 | 320 × 256 | 2 | 40 × 32 | 10K | 320 |
| 5 | 160 × 256 | 4 | 20 × 32 | 10K | 320 |
| 6 | text only | 2 | 40 × 25 | 8K | 320 |
| 7 | teletext | 8 | 40 × 25 | 1K | 40 |

Mode 2's sixteen are the eight colours and eight that flash. Mode 7 is different in every way, and has [its own chapter](09-mode-7.md).

**Mode 5** is what most of the examples use: four colours, 10K, and fast enough on both machines. It's a good first choice for a game.

## Not in lines, but in characters

You'd expect the second byte of the screen to be just to the right of the first. It isn't. It's **underneath**.

The screen is made of character cells, eight lines high. The first eight bytes are the cell in the top left corner, from its top line to its bottom one. The next eight are the cell to its right. When the row is finished, the next row of cells starts.

    &5800 &5808 &5810 ...        the top line of the screen
    &5801 &5809 &5811 ...
      .     .     .
    &5807 &580F &5817 ...        its eighth line
    &5940 &5948 &5950 ...        its ninth: the next row of cells

This comes from the 6845, a chip made for text screens, and it's the first thing everyone finds strange. It has a good side. Printing a character is eight bytes one after another, and moving along by a whole byte's width is adding 8.

Its bad side is going down. Seven times out of eight, the next line is the next byte. The eighth time, it's 313 bytes further on in modes 4 and 5, or 633 in modes 0 to 2:

```asm
  LDA addr : AND #7
  CMP #7 : BEQ next_row             \ the last line of a cell
  INC addr                          \ or just the next byte
```

A sprite routine that forgets this looks perfect until the sprite moves down a line.

## Points in a byte

### Two colours: modes 0, 3, 4 and 6

A bit is a point, and bit 7 is the one on the left. A letter's shape can be copied straight in.

### Four colours: modes 1 and 5

Four points a byte, two bits each, and the two bits aren't together. The top half of the byte has every point's high bit, and the bottom half has every point's low bit:

| Point | 0 (left) | 1 | 2 | 3 |
|---|---|---|---|---|
| High bit | 7 | 6 | 5 | 4 |
| Low bit | 3 | 2 | 1 | 0 |

So a byte that's all colour 1 is `&0F`, all colour 2 is `&F0`, and all colour 3 is `&FF`. A point is moved one place to the right by shifting the byte right once.

That gives you a trick for shapes of one colour. Draw the shape with a bit a point, as in mode 4. Then take it four points at a time: in the top half of a byte it's colour 2, in the bottom half it's colour 1, and in both it's colour 3. The game in [chapter 19](19-a-small-whole-game.md) makes its shapes that way, with three macros.

### Sixteen colours: mode 2

Two points a byte, four bits each, taken alternately:

| Point | Bits, highest first |
|---|---|
| left | 7, 5, 3, 1 |
| right | 6, 4, 2, 0 |

So a left-hand point in colour 1 is `&02`, and in colour 7 is `&2A`; on the right they're `&01` and `&15`. White on both is `&3F`. Keep a table of them. Nobody works them out twice.

## Where's the point at X, Y?

For mode 5, with the screen at `&5800`:

- the row of cells is Y DIV 8, and each is 320 bytes
- the byte across is X DIV 4, and each is 8 bytes on
- the line in the cell is Y MOD 8
- and the point in the byte is X MOD 4.

The 6502 can't multiply, so the 320s go in a table, made as the program's assembled:

```asm
.row_lo
FOR n, 0, 31
  EQUB LO(screen + n * 320)
NEXT
.row_hi
FOR n, 0, 31
  EQUB HI(screen + n * 320)
NEXT
```

The 8 is easier than it looks. X DIV 4 times 8 is X with its bottom two bits cleared, times 2: one `AND` and one `ASL`. The `ASL` can overflow, as X goes up to 159, and the carry has to go into the high byte. Forget it, and everything past the 128th point lands on the left-hand side, a line or so out.

`ch05_plot.asm` has the whole routine, and draws a sine wave with it.

![A yellow sine wave](images/plot.png)

It puts a point in with three steps that you'll see everywhere:

```asm
  LDA (addr),Y
  AND clear,X                   \ make a hole
  ...
  ORA (addr),Y                  \ and fill it
  STA (addr),Y
```

## Don't plot points

Having learnt to plot a point, try not to. It takes around 100 cycles. A 16 by 16 sprite, a point at a time, would be 25,000, and a whole frame is 40,000. Draw whole bytes. A byte of mode 5 is four points for the price of one, and [chapter 8](08-moving-things.md) shows how to have that and still move smoothly.

## When the screen has moved

All of this is for a screen that starts where it did when the mode was chosen. If anything has scrolled, the top left corner is somewhere else ([chapter 7](07-hardware-scrolling.md)). Printing in the bottom right corner is enough to do it: the cursor moves on to the next line, and there isn't one. Keep text out of that corner, or every address you work out afterwards will be wrong by a row.

[‹ The MOS](04-the-mos.md) · [Contents](README.md) · [The 6845 and the video ULA ›](06-the-6845-and-the-video-ula.md)

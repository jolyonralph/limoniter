# 9. The blitter

[‹ The copper](08-the-copper.md) · [Contents](README.md) · [Sprites and the overlay ›](10-sprites-and-the-overlay.md)

The old blitter is there and does what it did, by its old registers. Beside it is a new one that's given its work in pixels. It finds its own shifts, masks and modulos, takes pixels of any size, and moves longwords, four at a time.

## A picture

It's given three things for each:

| | | |
|---|---|---|
| Where it is | `BLTASRCPTX`, `BLTBSRCPTX`, `BLTDSRCPTX` | **in bits**: the address by 8 |
| How wide | `BLTASRCWDX`, ... | pixels, in the upper half |
| Which corner to use | `BLTAORGX`, ... | across in the upper half, down in the lower |

And `BLTSIZEX`, one for all: height in the upper half, width in the lower.

**The upper half is across in an origin and height in a size.** Everybody gets that wrong once.

A program can't hold an address multiplied by 8, since nobody knows the address until it's loaded. So work it out as it runs:

```asm
BITS	MACRO
	move.l	#\1,d0
	lsl.l	#3,d0
	move.l	d0,\2(a5)
	ENDM
```

C isn't a picture of its own. It's what's at D already.

## Go

Writing `BLTFUNCX` starts it:

| Bits | |
|---|---|
| 31–24 | the size of a pixel, twice over: bits to a pixel in the top five, and which power of two in the next three. `$43` for 8 bits, `$84` for 16 |
| 23–21 | filling: exclusive, inclusive, and the first carry |
| 20 | the sum is made on each five bits of a 16-bit pixel |
| 16 | the low byte is a sum, not logic |
| 15–12 | the work: 2, 3 or 4 for a copy of one, two or three sources. 5, 6 or 7 for the same backwards. 8 a line, `$B` a tally, `$C` and `$D` a sort |
| 11–8 | which of D, C, B and A come and go by DMA |
| 7–0 | the logic, as it's always been, or the sum |

A source whose DMA is off is a constant: `BLTADATX`, `BLTBDATX`, `BLTCDATX`. So a block of colour is one write to `BLTADATX` and a copy of A with only D on.

**Don't touch any of its registers until it's done.** The old one put up with some of that. The document says that this one's results aren't defined.

[`examples/ch09_blits.s`](examples/ch09_blits.s) does each kind once.

![Balls copied, lit and dimmed; lines in and out of rectangles; blocks](images/blits.png)

## Through a mask

```asm
THROUGH	equ	PIXEL16|COPY3|USED|USEC|USEB|USEA|$CA	; B where A is 1, else C
```

The mask is A, and it's **a picture of pixels too**: all ones where the shape is. For 8-bit pixels it's a byte of `$FF`, not one bit. That costs memory. In return any shape goes to any place with no shift, no extra word and no mask for the edges.

A shape that's a whole rectangle needs no mask: copy it.

## Sums

With bit 16 the low byte is one of these:

| | |
|---|---|
| 1 | A + B |
| 2 | A + B + C |
| 3 | A − B |
| 4 | A + B, and no more than the most |
| 5 | A + B + C, the same |
| 6 | A − B, and no less than 0 |
| 7 | the average of A and B |

With bit 20 as well, red, green and blue are each added by themselves. That's light, in one blit: 4 for a lamp or an explosion, 6 for a shadow, 7 for glass. The third, fourth and fifth balls in the picture are those.

For bytes, a sum is of pens. That's useful if you've put your palette in order for it.

## Lines

| | |
|---|---|
| `BLTLMAPPTX`, `BLTLMAPWDX` | the picture, in bits, and its width |
| `BLTLEND1X`, `BLTLEND2X` | the ends, across and then down |
| `BLTLCOLORX` | the colour, repeated to fill the longword |
| `BLTLPATRNX` | 32 bits of pattern, turned as it goes |
| `BLTLCLPAX`, `BLTLCLPBX` | two corners of a rectangle |
| `BLTLPMSKX` | the bits that may change |
| `BLTLFUNCX` | start: `PIXELn\|LINE\|$CA` |

Bits 23 to 21 of the function are the clipping: 4 for inside the rectangle and 5 for inside but not its edge, 7 for outside and 6 for outside with the edge. The ends can be anywhere, off the picture too.

Bit 20 makes a line go on from another: its first pixel, which the last line drew, is left out, and the pattern carries on. Bit 17 draws one dot on each row, for filling.

## Filling

It works from right to left, so on a backwards copy, and it goes by **bits**. So it's for pictures of one plane: draw the outline with one dot a row, fill it, and use that as a mask. For blocks of chunky pixels you don't need it.

## Backwards

If the two rectangles overlap, and D is after A, copy backwards. An origin is then the **lower right** pixel of its rectangle, itself inside. *(Chosen.)*

## Sorting and counting

[`examples/ch09_sort.s`](examples/ch09_sort.s) has 128 values, sorts them and counts them, and the processor does none of it.

![Red bars in disorder, blue ones in order, and yellow ones that say how many](images/sort.png)

- **Sort** (`$C`) puts a rectangle's pixels in order, the smallest first *(chosen)*, where they are. With `$D`, B's pixels go wherever A's do, so a list of things can be sorted by a list of depths.
- **Tally** (`$B`) reads A and writes two longwords to D for each run of the same pixel: the pixel, and how many.

One after the other makes a histogram. That's the first half of choosing 256 colours for a picture.

The sort goes through the list again and again, taking one more to its place each time. So twice as many take four times as long. It's right for a few hundred.

## One blit after another

A game's frame is dozens of blits, and a processor that waits for each has no time for the game. Let the copper do it. Put them in a list, and have the blitter's end start the next:

```asm
.blit:	lea	32(a0),a1
	CLONG	COPBLITLC,a1		; go on here when this one's done
	CLONG	BLTDORGX,d0
	CLONG	BLTFUNCX,d1		; start it
	CLONG	COPRET,#0		; back to the picture's list till then
```

It's started by writing its address to `COPBLITLC`, and then `COINTREW`: bit 0 lets the blitter's end start the copper, and bit 16 asks for that now.

```asm
	move.l	#Blits,COPBLITLC(a5)
	move.l	#$00010001,COINTREW(a5)
```

[`examples/ch09_chain.s`](examples/ch09_chain.s) has 24 balls, wiped and drawn every frame that way: 48 blits.

![Balls in a loop](images/chain.png)

**To know when it's all done, don't look at the blitter's busy bit.** Between two blits it isn't busy either. End the list with a write to `GENERALW`, a register that does nothing but hold a longword, and look for that in `GENERALR`.

## Who goes first

`PROPRI` and `BLTPRI` in `DMACONX` decide when the processor and the blitter both want the bus: the one that's named goes first, and with neither they take turns. `start.i` leaves it as the machine has it, with the processor first. Set **BBRSTENX** in any case. It lets the blitter use bursts of four longwords, and it's twice as fast.

---

[‹ The copper](08-the-copper.md) · [Contents](README.md) · [Sprites and the overlay ›](10-sprites-and-the-overlay.md)

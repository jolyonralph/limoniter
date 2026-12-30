# 8. The copper

[‹ The display](07-the-display.md) · [Contents](README.md) · [The blitter ›](09-the-blitter.md)

The copper you know is still there, and old lists run on it. There's also a new one: the same chip, with instructions of longwords, chosen by using `COPENX` in `DMACONX` and not `COPEN` in `DMACON`. **They're two languages.** A list for one is nonsense to the other, so use the right bit.

`aaa.i` has a macro for each instruction, which puts it at `(a0)+`.

## MOVE

```
first   (n-1) << 16 | register
then    n longwords
```

One MOVE fills `n` registers, running, up to 256 of them. That's how a line can have a palette of its own:

```asm
	CMANY	COLORNW,16		; sixteen colours follow
```

For a register of 16 bits, write the word in both halves of the longword. `CWORD` does.

## WAIT and SKIP

```
first   line << 16 | pixel | 1
then    a mask: the bits of line and pixel that count
        bit 31  this exact place, and no later
        bit 15  don't wait for the blitter
        bit 0   it's a SKIP
```

Lines go to 2047, and pixels by fours. `$07FF87FC` is the mask to use: all of the place, and never mind the blitter. There's no trick for lines after 255.

`CEND` waits for a line there isn't, as ever.

## Its turn on the bus

The copper gets every second cycle at most, and only what's left by everything above it. That's plenty for a few MOVEs. For more, set **COPPRI** in `DMACONX`: it may then have every cycle. The next WAIT that ends puts that back, so set it once for each.

[`examples/ch08_colours.s`](examples/ch08_colours.s) fills all sixteen pens of a picture on each of 300 lines. That's 4,800 colours from a picture of four bits.

![A sheet of colours, and four bars below](images/colours.png)

```asm
	CWAIT	line,0
	CLONG	DMACONX,#SETCLRX|COPPRI
	CMANY	COLORNW,16
	...				; sixteen longwords
```

## Calling a list

There are four lists. `COP1LC` begins the frame. `COPJMP2`, `3` and `4` go to where the other `COPxLC` point. So a list can be used again and again:

```asm
	CLONG	COP2LCX,a1		; where to go on, after this
	CLONG	COP3LC,#Bar
	CLONG	COPJMP3,#0
```

and `Bar` ends with a write to `COPJMP2`. The four bars in the picture are one list, called four times.

For that to work, its WAITs can't have line numbers in them. That's what bit 31 and the mask are for: "pixel 12 of a line, whichever it is":

```asm
	move.l	#12|1,(a0)+
	move.l	#$800087FC,(a0)+	; only the pixel counts, and only exactly
```

**Write `COP3LC` after the WAIT, and not at the top of the list.** The next section says why.

## Three things at once

The copper has levels, as a processor has interrupts:

| Level | Begins when | At |
|---|---|---|
| 3 | the frame does | `COP1LC` |
| 2 | a WAIT is over | where the WAIT was |
| 1 | the blitter's finished | `COPBLITLC` |

A higher one stops a lower one, which goes on afterwards. A WAIT doesn't sit there: it ends its level and gives the copper to whatever's below. So your picture's list and a chain of blits run side by side, and the picture always wins.

Two things follow:

- **`COPPRI`, `COP3LC` and `COP4LC` belong to the level.** When it ends, by a WAIT, they go back to what they were.
- A list for the blitter ends with `COPRET`, which goes back and waits for the next blit, or with `COPRETC`, which goes back and doesn't.

[Chapter 9](09-the-blitter.md) uses this.

## What it may write

Registers from `$080` to `$1FF`, `$280` to `$3FF` and from `$490` on are always allowed. The rest, the blitter's among them, need `COPCON` bit 1. The blitter's own level always may. *(Chosen. The document has it set whenever a level begins, but an old list can end by writing something it can't, and the machine must survive that.)* A list that writes what it may not is stopped until the next frame.

## Timing

On an old Amiga you know to a pixel where a MOVE lands. Here you don't. The copper shares the bus with sound, sprites, refresh and everybody, and any of them may be in front of it. So:

- A colour changed in the middle of a line may wander by some pixels. Hide the change in the border, or use a sprite.
- Never assume that so many MOVEs take so many pixels.
- A WAIT near the end of a line may be over on the next.

What's changed in the border on one line, for the next, is as steady as it ever was.

---

[‹ The display](07-the-display.md) · [Contents](README.md) · [The blitter ›](09-the-blitter.md)

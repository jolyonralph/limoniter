# 4. Drawing and pixels

[‹ A first program](03-a-first-program.md) · [Contents](README.md) · [Programs for every Amiga ›](05-programs-for-every-amiga.md)

## What a pixel is

On a chunky screen a pixel is one byte or one word, and the next one is beside it:

| Mode | A pixel |
|---|---|
| 256 colours | `PPPPPPPP`, a pen |
| 32,768 colours | `0RRRRRGG GGGBBBBB`, five bits of each |

To put one there you write it. On a screen of eight planes you'd read, change and write eight bytes. That's the whole reason to want this.

The top bit of a word isn't a colour. A genlock can use it: see [chapter 12](12-genlock.md).

## Three ways to put pixels on a screen

**1. The calls that take arrays.** They clip to windows, and are safe anywhere:

| Call | Takes | |
|---|---|---|
| `WriteChunkyPixels` | a byte to a pixel, pens | 3.1 has it, for all screens |
| `ReadChunkyPixels` | the same, the other way | new in 3.3 |
| `WriteRGBPixels` | 3 or 4 bytes of red, green and blue, or the screen's own words | new |
| `ReadRGBPixels` | the same, the other way | new |

**2. The blitter, by `BltBitMap` and its relatives.** Get your picture into a bitmap of the same kind as the screen's, and copying is then as fast as the machine can do it. The way to get such a bitmap is to name the screen's as its friend:

```asm
	move.l	Screen,a0
	lea	sc_BitMap(a0),a0	; the friend
	move.l	#320,d0			; width
	move.l	#200,d1			; height
	moveq	#8,d2			; depth
	moveq	#0,d3			; flags
	jsr	_LVOAllocBitMap(a6)
```

Without a friend you get planes, and every copy from them to the screen is a conversion. That works, and it's slow.

A bitmap one plane deep stays a plane, whatever its friend. That's what a mask should be.

**3. Your own code, by `LockChunky`.** This is for games.

## Writing the pixels yourself

[`examples/ch04_pixels.s`](examples/ch04_pixels.s) works out a tunnel in 320x240, a frame at a time.

![A tunnel in orange and blue](images/tunnel.png)

```asm
	move.l	Screen,a0
	lea	sc_BitMap(a0),a0
	lea	Info,a1
	jsr	_LVOLockChunky(a6)
	tst.l	d0
	beq	.end			; not chunky: nothing's locked
```

It answers the first pixel's address, and fills in `Info` with five longwords: that address, the bytes from one row to the next, the width, the height, and the bytes to a pixel.

**Use the bytes to a row that it gives you.** They aren't always the width. A row is as long as a multiple of 16 pixels, and it may be longer.

Then write, and call `UnlockChunky`:

```asm
	move.l	Screen,a0
	lea	sc_BitMap(a0),a0
	jsr	_LVOUnlockChunky(a6)
```

While it's locked you have the blitter, and nobody else can draw. So:

- Lock for a copy, not for a calculation. A few milliseconds is right.
- Call nothing that draws between the two. It would wait for the blitter that you have, for ever.
- Your pixels aren't clipped. Do this on a screen of your own, with nothing in front.

## Work in fast RAM

The example makes each picture in its own memory and copies it to the screen when it's done. It looks like a waste, and it isn't.

- The 68030's cache holds fast RAM and not video RAM, and a read from video RAM is slower by itself. [Chapter 15](15-speed-and-timing.md) has the numbers.
- You see whole pictures and never half of one.

If each pixel's written once and never read, skip the copy and write to the screen. AAADoom draws that way.

## In 256 colours or 32,768?

A byte is half as much to move as a word, and that's nearly all there is to it. What costs in 32K is your own code, and not the display: the picture's fetch hardly takes the bus from anyone in either. Shading by a table is a lookup in both. Mixing two colours is easy in neither, unless the blitter does it ([chapter 9](09-the-blitter.md)).

## Two pictures in turn

`AllocScreenBuffer` and `ChangeScreenBuffer` work on these screens as on others. The old way with `AllocDBufInfo` does too.

---

[‹ A first program](03-a-first-program.md) · [Contents](README.md) · [Programs for every Amiga ›](05-programs-for-every-amiga.md)

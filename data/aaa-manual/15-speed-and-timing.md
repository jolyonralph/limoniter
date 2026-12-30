# 15. Speed and timing

[‹ The DSP3210](14-the-dsp.md) · [Contents](README.md) · [Converting AA games and demos ›](16-converting-aa-games-and-demos.md)

## What things take

[`examples/ch15_timing.s`](examples/ch15_timing.s) times ten things, with the picture off, with one of 256 colours, and with one of 32,768.

![Ten groups of three bars, the three nearly alike](images/timing.png)

In lines of a 640x480 display. There are 525 of them in a frame, 31.8 microseconds each:

| 256 by 256 pixels | Amiga 1600 | Amiga 5000 | |
|---|---|---|---|
| A block, 8 bits | 74 | 81 | |
| A copy, 8 bits | 148 | 162 | |
| Through a mask, 8 bits | 297 | 324 | three pictures read, and one written |
| Two added, 8 bits | 222 | 243 | |
| A copy, 16 bits | 288 | 314 | |
| **100 lines of 256 pixels** | 415 | 550 | |
| **65,536 bytes by the processor** | | | sixteen `move.l`s, again and again |
| Read from video RAM | 304 | 240 | |
| Written to video RAM | 304 | 239 | |
| Read from fast RAM | 173 | 57 | |
| Written to fast RAM | 132 | 48 | |

The blitter's the same chip in both. It's a little slower on the Amiga 5000, where the processor waits in a tighter loop: each time it asks whether the blitter's done, that takes the bus from it.

What to take from it:

- **The picture costs almost nothing.** The three bars in each group differ by one or two in a hundred. That's what Linda's for.
- **Let the blitter fill and copy.** It copies a byte in half the time the 68030 takes to write one, and the processor's free meanwhile.
- **Work in fast RAM**, and touch video RAM once for each pixel.
- **Lines are short of ideal.** One pixel is a read and a write of a longword, whatever its size. Level ones are quicker, and a block one pixel high is much quicker.
- **Without `BBRSTENX` the blitter takes twice as long.** A block's 158 and not 74.

So in a frame of 640x480 in 256 colours, the Amiga 1600 can fill about one and a half whole screens, or copy three quarters of one, or draw about a hundred shapes of 32 by 32 through masks. That's at 60 frames a second. At 50 on a television, there's a fifth more.

## The bus

One cycle is 4 clocks of 14.3 MHz and moves one longword. A burst is 7 clocks and moves four. So a burst is more than twice as good, and everything that can use one should.

Who gets a cycle, from the top:

1. The overlay, which can't wait
2. Refresh, one cycle in 224 clocks
3. Interrupts, disk and the eight sounds
4. Sprite 0, the picture's fetch, sprites 1 to 7
5. The copper, every second cycle (or all, with `COPPRI`)
6. The processor and the blitter, by `PROPRI` and `BLTPRI`

The picture's fetch is one cycle for each piece of a line that's in one 2048-byte row of the RAM. The rest comes out of the RAM's side door while others use the bus. That's what video RAM is, and why it's called so.

## The processor

- The 68030 has 256 bytes of cache for code and the same for data. **Keep the inner loop inside 256 bytes.** It makes more difference than which instructions are in it.
- It reads fast RAM in 5 clocks and writes it in 4. A write goes on by itself while the next instruction runs, if that doesn't need the bus.
- A multiplication is about 28 clocks for a word, and 44 for a longword. Tables win if they fit in the cache.
- The 68040 has 4K of each, and writes stay in it. The 68060 does two instructions at once.
- The 68060 leaves `mulu.l` with a 64-bit result, `divu.l` of one, `movep` and some others to software, which takes many times as long. Don't use those in a loop.

These come from Motorola's manuals, and the emulation keeps to them closely enough to compare one routine with another. It isn't exact to a clock.

## Measuring your own

Turn the border white when you start and black when you've finished:

```asm
	move.l	#$FFFFFF,COLORNW(a5)
	bsr	Draw
	move.l	#0,COLORNW(a5)
```

The white is what you used. Colours change at once, so it's exact. (Leave `BRDBLNK` out of `BPLCON3`, or the border's black whatever you do.)

For numbers, `VHPOSRX` has the line in its upper half and the pixel in the lower. Read it before and after. Look at it seldom while you wait, for each look takes a cycle from what you're measuring.

---

[‹ The DSP3210](14-the-dsp.md) · [Contents](README.md) · [Converting AA games and demos ›](16-converting-aa-games-and-demos.md)

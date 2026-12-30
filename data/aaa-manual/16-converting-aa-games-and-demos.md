# 16. Converting AA games and demos

[‹ Speed and timing](15-speed-and-timing.md) · [Contents](README.md) · [Index of registers ›](17-registers.md)

You have a game or a demo for the A1200 or A4000, and its source. This chapter gets it running on AAA, and then makes it worth having done.

**A program that opens its screens by the system needs nothing.** It runs, and in [chapter 5](05-programs-for-every-amiga.md)'s way it can have AAA's screens too. The rest of this is about programs that go to the chips.

## Why it doesn't just run

AAA was made to run what was written for OCS and ECS. **It doesn't have AA's additions.** The two were designed side by side, and where AA found room in an old register, AAA has often put something else there:

| Register | On AA | On AAA |
|---|---|---|
| `$07C` | `LISAID`, `$F8` below | `MONICAID`, `$F0`. So the program says that it needs AGA, and stops |
| `$1FC` | `FMODE`: how wide fetches are, and sprites | Nothing there. A write does nothing |
| `BPLCON0` bit 0 | lets a few bits of `BPLCON3` work | lets **all of AAA's** `BPLCON3` work |
| `BPLCON3` bits 15–13 | the bank of 32 colours | line repeats, and the kind of pixel |
| `BPLCON3` bit 9 | the lower half of a colour (`LOCT`) | part of the **pixel clock** |
| `BPLCON4` 15–8 | turns pens over | the same, but only with `BASEN` |
| `BPLCON4` 7–0 | the sprites' colours | the same |
| `BPLCON0` bit 4 | the eighth plane | the same |

So a palette written AA's way sets the wrong 32 colours eight times over, and while it's at it changes the pixel clock and the kind of picture. This is `ch16_before.s` on an AAA machine, with only its ID check changed:

![Black, with a few dashes and a red line](images/convert-raw.png)

## A game to convert

[`examples/ch16_before.s`](examples/ch16_before.s) is a piece of a game for the A1200, written as many were: eight interleaved planes at 320x256, ten balls by the blitter through masks, a sky by the copper in 24-bit colours, and a sprite 64 wide. Run it with the Amiga set to A1200. [`examples/ch16_after.s`](examples/ch16_after.s) is the same for AAA. Both include `ch16_art.i`, the pictures "from the game's disk", which are in planes.

| Before, on an A1200 | After, on the Amiga 1600 |
|---|---|
| ![Ten balls over stripes. The border's white nearly to the bottom](images/convert-before.png) | ![The same. The border's white for a short way](images/convert-after.png) |

The white in the border is how long it takes to draw a frame: to line 288 of 313 on an A1200, and to line 75 on AAA. There's no room for an eleventh ball in the first. In the second there's room for dozens.

Do it in two steps, and have it running after the first.

## Step 1: make it run, still in planes

Six changes, and none of them to the drawing:

1. **The ID.** Look for AAA by `VPOSR` ([chapter 2](02-the-machine.md)). Keep the check for AA beside it if you want one program for both.
2. **Clear bit 0 of `BPLCON0`.** `BPLCON3` is then as harmless as on ECS, whatever's written to it. `$0211` becomes `$0210`.
3. **The palette.** 256 longwords to `COLORNW`, and that's all. It replaces the loop with eight banks and two halves:

   ```asm
   	lea	Palette,a0
   	lea	COLORNW(a5),a1
   	move.w	#255,d0
   .colour: move.l	(a0)+,(a1)+
   	dbra	d0,.colour
   ```

4. **`DDFSTOP`.** With `FMODE` at 3 an AA program fetches in lots of 64 pixels, and its `DDFSTOP` is where the last lot begins: `$B8` or thereabouts, for 320 pixels. AAA goes by what it says. Use ECS's numbers: `$38` to `$D0`.
5. **The low halves of colours in copper lists.** Take out the `LOCT` ones. What's left has 12 bits. That will do until step 2.
6. **Wide sprites.** Turn them off for now.

That's enough for this:

![The game with its sky in bands and no sprite](images/convert-planes.png)

It's right, except for the bands in the sky and the sprite. It's also no faster, since the old blitter and eight planes are what they always were. Now you have something that works, to compare every later change with.

**Check your copper list as well.** On AA the copper may write some registers without `COPCON`, and here it may write the same ones as on ECS.

## Step 2: pixels, and not planes

### The artwork

Don't draw it again, and don't convert it by hand. Turn it into pixels as it's loaded:

```asm
	lea	Back,a0			; interleaved planes
	lea	Clean,a1		; a byte to a pixel
	moveq	#320/8,d0
	move.w	#256,d1
	bsr	PlanesToPixels
```

The routine is in `ch16_after.s`. It's slow, taking about two seconds for a whole screen on the 68030, so a finished game would save the converted files. The memory's the same: eight planes and one of bytes are equally large.

The planes can be in fast RAM now, and only the pixels need video RAM.

**Pictures of 16 or 32 colours** needn't become 8 bits. Half 4 takes half as much, if the whole display's 16 colours, and otherwise they can have their own 16 pens of the 256: convert to bytes and add 16, 32 and so on.

### The masks

A mask becomes a byte to a pixel, `$FF` or 0. If pen 0 is what's clear, the picture makes its own:

```asm
.mask:	tst.b	(a0)+
	sne	(a1)+
	dbra	d0,.mask
```

### The blits

This is where the time was. Here's one ball before:

```asm
	mulu.w	#320,d1			; the line, in interleaved planes
	move.w	d0,d2
	lsr.w	#4,d2			; the word
	add.w	d2,d2
	...
	and.w	#15,d0
	ror.w	#4,d0			; the shift, in both control words
	move.w	d0,$42(a5)
	or.w	#$0FCA,d0
	move.w	d0,$40(a5)
	move.l	#Mask,$50(a5)
	move.l	#Ball,$4C(a5)
	lea	(a2,d1.l),a0
	move.l	a0,$48(a5)
	move.l	a0,$54(a5)
	move.w	#(256<<6)|3,$58(a5)	; 32 lines of 8 planes, 3 words
```

and after:

```asm
	swap	d0
	move.w	d1,d0			; across, and down
	move.l	d0,BLTDORGX(a5)
	move.l	#THROUGH,BLTFUNCX(a5)
```

The rest is written once a frame, for it's the same for all. Throw away the third word, the last word mask, the modulo of −2, and whatever drew at sixteen shifts from sixteen copies.

**Going off the edge** is easier too. Take what's outside from the size and add it to the source's origin, one pixel at a time if you like.

If your game's blits come from an interrupt or a queue, look at [chaining](09-the-blitter.md). It does the same with no processor.

### The copper

Use the new kind, and turn on `COPENX` where you had `COPEN`. A list converts line by line:

| | Before | After |
|---|---|---|
| Wait for line 300 | two WAITs, for 255 and then 44 | one |
| A colour of 24 bits | four MOVEs, with the banks | one |
| Sixteen colours | up to 34 | one, with sixteen longwords |
| Plane pointers | 16 | one |

**A split in the middle of a line** has to go: a different scroll or set of planes on the left and the right. Those registers count from the next line now ([chapter 7](07-the-display.md)). Make it with two playfields, the overlay or a sprite. Splits by colour alone work, though they may wander a little. So do all splits between one line and another.

The same goes for sprites used twice on one line, and for writing `BPL1DAT` by the copper.

### The sprites

The picture's data stay as they are. What changes:

- `FMODE` said how wide, and `SPRxPOSX` does now. Put it in the copper list too.
- The position's two words of split-up bits become two longwords of plain numbers.
- Wide ones begin at a multiple of 16. AA was happy with 8.
- Across is in high resolution pixels, so twice what you had, and the finer pixels are there if you want them.

### Scrolling

The pointer moves by a longword, which is 4 pixels of a byte each, and `BPLCON1` does the 0 to 3 between. On AA with `FMODE` it was 64 and 0 to 63. Pictures wider than the screen, extra columns at the edge, and wrapping round all work the same.

### Chunky to planar

A 3D game or demo for AA has a routine that turns its pixels into planes, and it's often a third of its time. **Delete it.** Have the drawing go to a buffer in fast RAM, and copy it. Or draw straight to the screen, if nothing's drawn twice. The kind of pixel can be 16 bits, and then lighting needs no palette.

If the pixels were for HAM8, use 16 bits or hybrid. There's nothing to work out from one to the next.

### Sound

A player for Paula goes on working. Leave it. Later, the other four channels are a good place for effects: they can't cut into the music.

## Timing

Keep the PAL display to begin with (`TELEVISION equ 1`), as the example does. The game's then at 50 frames a second, and all its speeds are right. 640x480 and 320x240 are 60, so a game that counts frames runs a fifth fast. When everything works, change it to go by time, and then choose your screen.

**Loops that wait by counting** were wrong on an A4000 already. They're worse on a 68060. Look for `dbra` with nothing in it.

## Other things that catch people

- **Memory.** There's 4 MB of video RAM where the A1200 had 2 of chip, and always fast RAM. A program that loads all of itself into chip RAM works, but slowly: change its sections.
- **Self-modifying code** and code you've loaded yourself need the cache cleared: `CacheClearU` before the system's stopped, or `cpusha` and `cinva` by processor afterwards.
- **`BPLCON0` and `BEAMCON0` written to by habit.** Modes of your own (DblPAL and such) need AAA's registers and lock. Without that the write does nothing.
- **The disk.** Your loader gets high-density drives with the ordinary disks in them. If it reads tracks itself it'll go on doing so.
- **`$DFF0xx` through a mirror.** The registers are at `$DFF000` to `$DFFFFF` now. A program that used `$DFFxxx` with the wrong middle digit, since it came to the same, now gets another register.

## How long does it take?

The before and after here are the honest measure. Of the program's parts, the arithmetic of words, shifts and interleaved planes went, the copper list got shorter, `PlanesToPixels` was added, and what decides where things go wasn't touched. A real game is mostly that last part.

---

[‹ Speed and timing](15-speed-and-timing.md) · [Contents](README.md) · [Index of registers ›](17-registers.md)

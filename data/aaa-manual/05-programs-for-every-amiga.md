# 5. Programs for every Amiga

[‹ Drawing and pixels](04-drawing-and-pixels.md) · [Contents](README.md) · [Taking the hardware ›](06-taking-the-hardware.md)

A program can use AAA's screens where there are any and still run on an A1200, with little more code. The trick is what to ask.

## Ask about the thing, not the machine

| Don't ask | Ask |
|---|---|
| what chips are there | is this mode there? `ModeNotAvailable` |
| what's the Kickstart's version | will `OpenLibrary` give me graphics.library 43? |
| is it a chunky screen, by its mode's number | does `LockChunky` answer? |

A machine with Kickstart 3.3 and no AAA chips has none of the modes. A person can open your window on a planar Workbench on an AAA machine. A graphics card's screens may answer some and not others. Each question above has the right answer in every one of these.

## Never call what isn't there

`LockChunky` is at -1104 from the library's base. On 3.1 there's no such place: the jump goes into whatever memory's before the library, and the machine crashes. So look at the version first:

```asm
	move.l	GfxBase,a6
	cmp.w	#43,20(a6)		; lib_Version
	blo	.planes
```

## The tunnel for all of them

[`examples/ch05_anyamiga.s`](examples/ch05_anyamiga.s) is chapter 4's tunnel, changed in three places.

![The same tunnel on an A1200](images/tunnel-a1200.png)

**It opens any graphics.library from 39**, which is AA's, and not only 43.

**It asks for the mode, and has another ready:**

```asm
	move.l	#AAAMODE,d0
	jsr	_LVOModeNotAvailable(a6)
	tst.l	d0
	beq	.mode
	move.l	#AAMODE,ScreenTags+4	; 320 wide in planes
```

**It puts the picture up by whichever way there is.** `LockChunky` if there's a version 43 and it answers, and `WriteChunkyPixels` if not. That one works on every kind of screen from 3.1 on. It turns the bytes into planes, and that's slow. This example shows about eight pictures a second on the AAA Amiga and twenty on the Amiga 5000, and an A1200 with no fast RAM takes two seconds for each. So it takes a while to notice your click there. A game for the A1200 would have a chunky-to-planar routine of its own, and a smaller picture.

## SetPatch

The AA chips do no more than ECS's until something tells the system otherwise, and that something is `SetPatch`, in every hard disk's `Startup-Sequence`. A floppy that starts straight into your program may not have it. Then there are no 256-colour modes on an A1200, and the reason isn't obvious. So the example asks for them itself:

```asm
	moveq	#-1,d0			; the best there is
	jsr	_LVOSetChipRev(a6)
```

On an AAA machine with 3.3 there's nothing to switch on.

## What else differs

- **The size.** 320x240 on AAA, 320x256 on a PAL A1200, 320x200 on an NTSC one. Work your layout out from the screen's own `Width` and `Height`.
- **The speed**, by more than ten times. Go by time, and not by frames: AAA's screens are sent 60 times a second, and PAL's 50.
- **The palette** is the same call for all: `LoadRGB32`, 32 bits to each gun.
- **A pen for part of a picture.** `BestModeID` and `ObtainBestPen` do what they did.

---

[‹ Drawing and pixels](04-drawing-and-pixels.md) · [Contents](README.md) · [Taking the hardware ›](06-taking-the-hardware.md)

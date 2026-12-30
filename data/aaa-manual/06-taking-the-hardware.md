# 6. Taking the hardware

[‹ Programs for every Amiga](05-programs-for-every-amiga.md) · [Contents](README.md) · [The display ›](07-the-display.md)

To program the chips yourself you stop the system, and at the end you start it again as if nothing had happened. `examples/start.i` does both. Include it, and write two routines: `Init`, called once, and `Frame`, called at the start of every frame. A click ends the program.

```asm
	include	"aaa.i"
	include	"start.i"

Init:	...			; a5 is $DFF000 in both
	rts
Frame:	...
	rts
```

[`examples/ch06_start.s`](examples/ch06_start.s) is the least that shows something: a picture with 32 reds across and 32 greens down, and blue where the two have bits in common.

![Squares of red and green in 32,768 colours](images/start.png)

## What start.i does

**On the way in:**

1. Looks for the chips, by `VPOSR`, and leaves if they aren't there.
2. Opens an empty screen in the mode it wants. That sets the monitor up, and it's the cheapest way to have the system put its own display back later.
3. `OwnBlitter` and `WaitBlit`: nobody's in the middle of a blit.
4. `WaitTOF` twice, so that the new screen is showing.
5. `Disable`: no interrupts, so no other tasks.
6. Keeps `DMACONR`, `DMACONRX` and `ADKCONR`, and turns all DMA off, by both registers.

**On the way out**, the reverse, and these matter:

- Stop the sprites, the overlay, the copper and every sound.
- `COINTREW` to 0, so that the blitter's finishing doesn't start your copper list again.
- `BLTPMSKX` to all ones. The system's blits don't set it.
- The system's own copper list (`copinit`, 38 bytes into GfxBase) back in `COP1LCX`. If you've changed the kind of display it writes this itself. If you haven't, it doesn't, and the screen stays blank.
- DMA on again as it was. **The old register first and then the new one.** The other way round, turning the old bits on puts away the new ones you've just restored.

If something of yours runs by itself, such as the DSP, stop that as well. Put `LEAVE equ 1` before the include and a routine `Leave` in your program.

## Two kinds of monitor

By default the display's 640x480, at 31 kHz and 60 frames a second. `TELEVISION equ 1` before the include makes it PAL's instead: 312 lines, 15 kHz, 50 frames a second. A genlock needs that, and so may a program that was written for an older Amiga.

## With no system at all

`start.i` has a second way in, four bytes after the first, for a program that starts from a boot block. It sets the monitor up by itself. Limoniter's tests use it: they run these examples with no Kickstart.

## Waiting

**For the next frame**, clear the vertical blank's bit in `INTREQX`, and wait for it to come back:

```asm
WaitFrame:
	move.w	#$0020,INTREQ(a5)
	move.w	#$0020,INTREQ(a5)
WaitBlank:
	btst	#5,INTREQRX+3(a5)
	beq	WaitBlank
	rts
```

Clear it twice. A 68040 or 68060 can be looking at it before the first write has reached the chip. And clear it *first*. If you wait and then clear, a frame's work that takes too long finds the bit set already, and starts at once on the picture that's still being shown. One of these examples did, and half its disc was missing.

**For the blitter**, `DMACONRX` bit 14, in the same way as ever:

```asm
WaitBlitter:
	btst	#6,DMACONRX+2(a5)
	bne	WaitBlitter
	rts
```

**Never by counting instructions.** The next person has a 68060.

## Interrupts

The levels and vectors are the 68000's, and there are more things that can ask: channels 4 to 7, a channel that ran out of data, a line whose picture didn't come in time. They're all in `INTENAX` and `INTREQX`, and [the index](17-registers.md) has their bits.

On a 68030 and later the vectors are at `VBR`, which isn't always 0. Read it with `movec`, in supervisor mode, before you write a vector.

An interrupt is cleared at its source, by `INTREQX`, and then the routine ends. Read the register back once before `rte`, or a fast processor may take the same one twice.

## Finding what's wrong

There's no Guru to read once the system is gone, but the built-in Amiga's debugger is outside the machine, so it works all the same. Set a breakpoint beside a line and press F9, or press **Debug** on the Amiga's bar.

- **A crash** stops on the instruction that did it, with the registers from just before. An exception that you've given a handler of your own isn't a crash.
- **A watchpoint** on a place in memory stops when it's written, and says if it was the blitter or a drive that did it, and not the processor. That finds the blit that's one row too tall.
- **Beam, copper and blitter** shows the line the beam is on, the copper's list at the instruction it's in, whether the blitter's busy, and what kind of screen the chips have been told to show.
- **AAA's registers** are there by name, those that aren't 0, with what you wrote last to those that can't be read.

While it's stopped the whole machine is: the beam, the sound and the DSP wait too, so a program that races the beam still wins when it goes on.

---

[‹ Programs for every Amiga](05-programs-for-every-amiga.md) · [Contents](README.md) · [The display ›](07-the-display.md)

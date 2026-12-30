# 1. Introduction

[Contents](README.md) · [The machine ›](02-the-machine.md)

AAA was the chip set Commodore designed to follow AA. The first chips were made and shown working; the machines they were for never were. This manual is about writing programs for an Amiga that has them: the two built into Limoniter, and any that's made to the same description, in an FPGA for instance.

There are two ways to program one, and the manual has both:

- **With the system** (chapters 3 to 5). Kickstart 3.3 is 3.1 with AAA's screens and a few new calls. Your program opens a screen, draws, and shares the machine with others. It can run on an A1200 too. Do this for tools, and for games that don't need every cycle.
- **On the hardware** (chapters 6 to 14). You stop the system, have the chips to yourself, and give everything back at the end. Do this for demos, and for games that do.

Chapter 16 is for people with something written already: how to turn a game or a demo for AA (the A1200 and A4000) into one for AAA.

## What you need to know already

Some 68000 assembly, and what an Amiga's copper, blitter and bitplanes are. If you don't, *How To Code* (also in the Help menu) starts from nothing, and all it says about the older chips is true of these.

## The examples

Every chapter that shows how to do something has a whole program that does it, in the `examples` folder. To try one:

1. Choose **Retro, Amiga, Copy the AAA manual's examples to a folder**.
2. Open one, say `ch06_start.s`.
3. Press **F9**, with the built-in Amiga's model set to **Amiga 1600** or **AAA Amiga 5000**. It assembles, goes on a floppy, and starts.

The system's part needs Kickstart 3.3. Limoniter makes that from your own 3.1 ROM, which you tell it about in Settings.

They're short, and written to be read and not to win prizes for speed. They're under CC0, as the whole manual is: use any of it, for anything.

`aaa.i` has the registers' names, `os.i` the system's calls, and `start.i` takes the machine and gives it back. The examples include them, so keep them beside yours.

## How far to trust it

Nobody can check this against a finished AAA Amiga. There isn't one. So the manual says where each thing comes from:

- Most is in Commodore's own description of the chips, from 1992 and 1993. The words here are ours, and the facts are theirs.
- Where that gives no answer, or two, Limoniter had to choose. The text says **(chosen)**, and [chapter 19](19-what-isnt-certain.md) lists all of those.
- The boards round the chips are ours: how the memory's laid out, the hard disk, the CD-ROM drive. Commodore's plans for those changed often.
- Kickstart 3.3 is ours altogether. Commodore never wrote a version for AAA.

Every example is assembled and run by Limoniter's tests, and the pictures here are what they drew. That shows that the manual and the emulation agree. It doesn't show that either is right about a chip nobody has.

## Numbers and words

`$` is hexadecimal. A **word** is 16 bits and a **longword** 32. **Video RAM** is what older Amigas call chip memory; AmigaDOS still does. A **pen** is a number that's looked up in the colour table. A **line** is one row of the display, from left to right.

---

[Contents](README.md) · [The machine ›](02-the-machine.md)

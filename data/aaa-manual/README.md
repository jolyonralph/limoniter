# The AAA Programming Manual

*How to program an Amiga with the AAA chips: with the system, and without it.*

By Comrade J and Mnemonic of Share and Enjoy. It's under **CC0**: use any of it, for anything.

> Nineteen chapters, and seventeen example programs. Limoniter's tests assemble every one, and run those that go to the hardware on its Amiga 1600. Chapter 1 says how far to trust the rest. Click a chapter to read it.

You'll need Limoniter's built-in Amiga with its model set to **Amiga 1600** or **AAA Amiga 5000**. (The manual calls them the Amiga 1600 and the Amiga 5000, and both of them AAA Amigas.) Chapters 3 to 5, and starting any example from a floppy, need Kickstart 3.3, which Limoniter makes from your own 3.1.

To see what the chips can do first, download the [AAA demo disk](https://limoniter.com/AAA-Demo-Disk.adf), open it in Limoniter and press F9. It has the boing ball, OS Bench and 24 tests and demos.

## Chapters

| | Chapter | Example |
|---|---|---|
| 1 | [**Introduction**](01-introduction.md): the two ways, how to run the examples, where the facts come from | |
| 2 | [**The machine**](02-the-machine.md): four chips, two machines, memory, old registers and new | |
| | **With the system** | |
| 3 | [**A first program**](03-a-first-program.md): the screen modes, 256 and 32,768 colours, pens, dragging | ch03_screen |
| 4 | [**Drawing and pixels**](04-drawing-and-pixels.md): bitmaps of pixels, the new calls, writing pixels yourself | ch04_pixels |
| 5 | [**Programs for every Amiga**](05-programs-for-every-amiga.md): one program for AAA and the A1200 | ch05_anyamiga |
| | **On the hardware** | |
| 6 | [**Taking the hardware**](06-taking-the-hardware.md): stopping the system, and starting it again | ch06_start |
| 7 | [**The display**](07-the-display.md): the eight kinds of pixel, windows, fetches, scrolling, monitors | ch07_kinds |
| 8 | [**The copper**](08-the-copper.md): 32-bit lists, lists that are called, three levels | ch08_colours |
| 9 | [**The blitter**](09-the-blitter.md): copies, masks, light, lines, sorting, chains | ch09_blits, ch09_sort, ch09_chain |
| 10 | [**Sprites and the overlay**](10-sprites-and-the-overlay.md) | ch10_sprites |
| 11 | [**Sound**](11-sound.md): eight channels of 16 bits | ch11_sound |
| 12 | [**Genlock**](12-genlock.md): which pixels are the video's | ch12_genlock |
| 13 | [**Discs and disks**](13-discs-and-disks.md): the CD-ROM drive and its music, floppies, the hard disk | ch13_cdplay |
| 14 | [**The DSP3210**](14-the-dsp.md): the Amiga 5000's other processor | ch14_dsp |
| 15 | [**Speed and timing**](15-speed-and-timing.md): what things take, and who gets the bus | ch15_timing |
| | **From AA to AAA** | |
| 16 | [**Converting AA games and demos**](16-converting-aa-games-and-demos.md): a game's scene before and after, step by step | ch16_before, ch16_after |
| | **To look things up in** | |
| 17 | [**Index of registers**](17-registers.md) | |
| 18 | [**Index of calls**](18-calls.md) | |
| 19 | [**What isn't certain**](19-what-isnt-certain.md): what we had to choose, and what isn't emulated | |

## Which chapters, if you're in a hurry

- **A tool, or a game with the system:** 3, 4, 5.
- **A demo:** 2, 6, 7, 8, 9.
- **Converting something for the A1200:** 16, and 7 and 9 when it sends you there.
- **Building the machine itself:** 2, 7 to 14, and 19 first.

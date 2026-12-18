# How To Code: the Atari 2600

*How to write games and demos for the Atari 2600 (the VCS): racing the beam, a line at a time.*

By Comrade J and Mnemonic of Share and Enjoy, made as How To Code v8 was for the Amiga and How To Code: the ZX Spectrum after it, and released under **CC0**: use any of it, for anything.

> Seventeen chapters, and nineteen example programs. Every example assembles with Limoniter's own assembler, for NTSC, PAL and SECAM, and runs on Limoniter's built-in 2600, where the test suite checks what it draws; all but one of the NTSC ones have been compared with MAME's 2600 too, pixel for pixel. Chapter 1 says what's been tested where, and what hasn't. Click a chapter to read it.

## Targets

The examples are cartridges for any **Atari 2600**: a 6507 at 1.19 MHz, 128 bytes of RAM, the TIA for the picture and the sound, and the RIOT for the timer and the joysticks. Each builds for **NTSC** (262 lines, 60 pictures a second), **PAL** or **SECAM** (312 lines, 50 a second) by changing one line at its top. All are 4K cartridges but chapter 13's, which are 8K and 16K.

## Chapters

| | Chapter | Examples |
|---|---|---|
| 1 | [**Introduction**](01-introduction.md): what this guide is, who it's for, how it was checked, CC0 | |
| 2 | [**Working with Limoniter**](02-working-with-limoniter.md): F9 to the built-in 2600, Stella or MAME, the debugger and the beam, the sprite and playfield painter | |
| 3 | [**The machine**](03-the-machine.md): the 6507, the TIA, the RIOT, and no screen memory; the memory map and every register | |
| 4 | [**The frame and the startup**](04-the-frame-and-the-startup.md): VSYNC, VBLANK, the picture and the overscan, on NTSC, PAL and SECAM; the startup the examples use | startup, 1 example |
| 5 | [**The kernel**](05-the-kernel.md): WSYNC, counting cycles, where a write shows, two-line kernels and vertical delay | 2 examples |
| 6 | [**The playfield**](06-the-playfield.md): 40 blocks from 20 bits, mirrored, repeated, or two different halves | 2 examples |
| 7 | [**Players, missiles and the ball**](07-players-missiles-and-the-ball.md): RESP0 and HMOVE, SetX, copies and widths, collisions | 3 examples |
| 8 | [**The six-digit score**](08-the-six-digit-score.md): 48 pixels from two 8-pixel players | 1 example |
| 9 | [**Colours and TV systems**](09-colours-and-tv-systems.md): 128 colours, PAL's 104, SECAM's 8, and black and white | 1 example |
| 10 | [**Sound**](10-sound.md): AUDC, AUDF and AUDV, which notes are in tune, a tune driver | 2 examples |
| 11 | [**Input**](11-input.md): joysticks, the console's switches, paddles | 2 examples |
| 12 | [**The timer and the game's thinking**](12-the-timer.md): where a game's logic goes, and how to know it fits | 1 example |
| 13 | [**Bank switching**](13-bank-switching.md): 8K and more (F8, F6, F4), and the Superchip's RAM | 2 examples |
| 14 | [**Speed**](14-speed.md): cycles, pages, tables, and twelve sprites from two | 1 example |
| 15 | [**A small whole game**](15-a-small-whole-game.md): Duck Row, from title to time up | 1 example |
| 16 | [**Releasing**](16-releasing.md): cartridge sizes and schemes, what to test, flash carts | |
| 17 | [**Further reading**](17-further-reading.md) | |

## Examples

In `examples/`. Each is a whole program, in the 6502 syntax that DASM and most 2600 programmers use, that assembles with Limoniter's own assembler and runs with F9. Most are built on one small startup, [`startup.asm`](examples/startup.asm), which makes the TV's frame, and [`vcs.asm`](examples/vcs.asm), which has the registers' names; [`startup_demo.asm`](examples/startup_demo.asm) is the smallest program on them. **Retro › Atari 2600 › Copy How To Code's 2600 examples to a folder…** copies them all to a folder of your own, and **File › New as › Atari 2600 game (6502, How To Code)** starts a new file with chapter 15's game, startup and all.

[WRITING.md](WRITING.md) says how the guide is written and its examples tested.

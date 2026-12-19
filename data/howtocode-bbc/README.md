# How To Code: the BBC Micro and the Electron

*How to write games and demos for Acorn's 8-bit computers: the MOS's way first, and then the hardware's.*

By Comrade J and Mnemonic of Share and Enjoy, made as How To Code v8 was for the Amiga, with the guides for the ZX Spectrum and the Atari 2600 after it, and released under **CC0**: use any of it, for anything.

> Twenty-one chapters, and twenty-one example programs. Every example assembles with Limoniter's own assembler, and runs on Limoniter's built-in machines, where the test suite checks what it draws, plays or saves. Acorn's ROMs can't be in a test suite, so it runs them on a small operating system written from the published guides. They've been run with Acorn's own ROMs as well. Chapter 1 says what hasn't been tested. Click a chapter to read it.

## Targets

The **BBC Micro Model B** (a 6502 at 2 MHz, 32K, the 6845 and the video ULA, the SN76489), the **Electron** (a 6502, 32K, and one ULA for everything else) and the **BBC Master 128**. Twelve of the examples run on all three as they are. The others use hardware that one or two of them have, and say so in their first lines.

## Chapters

| | Chapter | Examples |
|---|---|---|
| 1 | [**Introduction**](01-introduction.md): what this guide is, who it's for, how it was checked, CC0 | |
| 2 | [**Working with Limoniter**](02-working-with-limoniter.md): F9 to the built-in machines, the BeebAsm dialect, hover help, the debugger, the Mode 7 editor, Rebuild a program | startup_demo |
| 3 | [**The machine and its memory**](03-the-machine.md): the three machines, the memory map, PAGE and HIMEM | 1 example |
| 4 | [**The MOS**](04-the-mos.md): its calls, VDU codes, ESCAPE, vectors, events, errors | 1 example |
| 5 | [**The screen's memory**](05-the-screens-memory.md): the modes, and where every point is | 1 example |
| 6 | [**The 6845 and the video ULA**](06-the-6845-and-the-video-ula.md): the frame, screens of other shapes, the palette | 1 example |
| 7 | [**Hardware scrolling**](07-hardware-scrolling.md): sideways, up and down, and the wrap | 2 examples |
| 8 | [**Moving things**](08-moving-things.md): in step with the picture, EOR, masks, shifted copies | 1 example |
| 9 | [**Mode 7**](09-mode-7.md): teletext colours, double height, block graphics | 1 example |
| 10 | [**The keyboard and the joysticks**](10-the-keyboard-and-joysticks.md): what's typed, what's down, ADVAL | 2 examples |
| 11 | [**Sound**](11-sound.md): SOUND, envelopes, the Electron's one channel, the chip by hand | 2 examples |
| 12 | [**Interrupts and timers**](12-interrupts-and-timers.md): IRQ1V, the VIAs, a colour split | 1 example |
| 13 | [**Discs and tapes**](13-discs-and-tapes.md): whole files, errors, DFS, loading | 1 example |
| 14 | [**Sideways ROMs**](14-sideways-roms.md): the header, service calls, a `*` command | 1 example |
| 15 | [**The Tube**](15-the-tube.md): the 6502 second processor, and how not to break on one | 1 example |
| 16 | [**The Master**](16-the-master.md): shadow memory, two screens, sideways RAM, the 65C12 | 1 example |
| 17 | [**The Electron**](17-the-electron.md): its ULA, its slow memory, its two interrupts, one program for both | 1 example |
| 18 | [**Speed**](18-speed.md): cycles, unrolling, tables, code that changes itself | 1 example |
| 19 | [**A small whole game**](19-a-small-whole-game.md): Stardrop, from title to game over, on all three machines | 1 example |
| 20 | [**Releasing**](20-releasing.md): the disc, what to try it on, flashing | |
| 21 | [**Further reading**](21-further-reading.md) | |

## Examples

In `examples/`. Each is a whole program in BeebAsm's dialect that assembles with Limoniter's own assembler and runs with F9. They share [`acorn.asm`](examples/acorn.asm), which has the names of the MOS's calls and the hardware; [`startup_demo.asm`](examples/startup_demo.asm) is the smallest. **Retro › BBC Micro and Electron › Copy How To Code's BBC Micro examples to a folder…** copies them all to a folder of your own, and **File › New as › BBC Micro game (6502, How To Code)** starts a new file with chapter 19's game.

[WRITING.md](WRITING.md) says how the guide is written and its examples tested.

# 1. Introduction

[Contents](README.md) · [Working with Limoniter ›](02-working-with-limoniter.md)

This is a guide to writing games and demos in 6502 assembly language for Acorn's 8-bit computers: the **BBC Micro**, the **Electron** and the **BBC Master**.

They're good machines to learn on. The 6502 is small enough to keep in your head, and the BBC Micro runs it at 2 MHz, twice the speed of most other 6502 computers of its day. Its operating system, the MOS, is one of the best any 8-bit computer had: every call is documented, every one can be replaced, and a program that keeps to them runs on every Acorn. Underneath it, the hardware is simple, and there for you to use when the MOS is too slow.

That's also the shape of most of what follows. First the MOS's way, which works everywhere, and then the hardware's, which is faster and works on one machine. Good programs use both, and the skill is in knowing which to use where.

## Who it's for

You can program already, in something. You've seen assembly language, perhaps 6502 on another machine, and know what a register, a flag and a hexadecimal number are. You needn't know anything about Acorn's computers. If you had a BBC Micro at school and typed `*FX` commands without knowing why, you'll find out why.

If you've never written any 6502, read [Easy 6502](https://skilldrick.github.io/easy6502/) first, or the 6502 chapters of Acorn's own *Advanced User Guide* ([chapter 21](21-further-reading.md)).

## What it covers

- [Chapter 2](02-working-with-limoniter.md): from source to a running program with one key.
- Chapters [3](03-the-machine.md) and [4](04-the-mos.md): the machine, its memory, and the MOS.
- Chapters [5](05-the-screens-memory.md) to [9](09-mode-7.md): the picture.
- Chapters [10](10-the-keyboard-and-joysticks.md) to [13](13-discs-and-tapes.md): keys, sound, interrupts, and files.
- Chapters [14](14-sideways-roms.md) to [17](17-the-electron.md): ROMs, the second processor, the Master, and the Electron.
- Chapters [18](18-speed.md) to [20](20-releasing.md): making it fast, making it a game, and letting it go.

The chapters are for the BBC Micro Model B unless they say otherwise, and each says what's different on the Electron where it's different.

## How it was checked

Every fact here comes from a published source: Acorn's User Guides, the *Advanced User Guide* for each machine, the *Master Reference Manual*, Acorn's application notes, and the data sheets for the chips. [Chapter 21](21-further-reading.md) lists them. Where two of them disagree, the chapter says so.

Every example assembles with Limoniter's own assembler, and runs on Limoniter's built-in machines in its test suite, which checks what it draws, plays or saves.

There's something you should know about that. Acorn's ROMs are copyright, so they can't go into a test suite, and the tests run the examples on a small operating system written for the purpose. It does what the guides say each MOS call does. We've also run the examples in the same built-in machines with Acorn's own ROMs: MOS 1.20, the Electron's, and the Master's MOS 3.20. That found a mistake in our timing that the books have too ([chapter 6](06-the-6845-and-the-video-ula.md)). Two haven't met the whole of Acorn's software: saving a file has been tried on the Master's disc system and not on a Model B's or a tape, and the second processor's example not with Acorn's Tube ROM. **None of them has been run on a real machine.** You have better equipment than we had: Limoniter takes your own ROMs, and then F9 runs the examples on the real MOS.

Sound envelopes are the thinnest part. The test system plays every note at a steady level, so [chapter 11](11-sound.md)'s envelope is right by the book and unheard.

If you find something wrong, please say so. How To Code 7, for the Amiga, put it best:

> I won't be angry if 100 people point out the same mistake. If no one does and everyone tells me later that they knew - then I will!

## Free to use

The whole guide, text, pictures and code, is **CC0**: in the public domain, as far as the law allows. Copy the code into your game, sell the game, translate the guide. You don't have to ask, or say where it came from.

## How to read it

In order, if you're new to these machines, as far as chapter 8. After that, take what you need. Keep the examples open beside you: change a number, press F9, and see what happens. That's how everyone learnt this the first time.

[Contents](README.md) · [Working with Limoniter ›](02-working-with-limoniter.md)

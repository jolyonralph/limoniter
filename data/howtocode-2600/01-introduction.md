# 1. Introduction

[Contents](README.md) · [Working with Limoniter ›](02-working-with-limoniter.md)

How To Code: the Atari 2600 is a guide to writing programs for Atari's Video Computer System, the VCS, sold from 1977 and called the 2600 later. It's the strangest machine most programmers will ever write for, and one of the most enjoyable: it has 128 bytes of RAM and no screen memory at all. The processor makes the picture, line by line, as the TV's beam draws it. Every game on it is a race with the beam, won sixty times a second.

It's by **Comrade J and Mnemonic of Share and Enjoy**, and it's made as How To Code v8 was for the Amiga: a practical reference, every fact checked against the machine's own documentation, and every example a whole program that's been run. It ships inside **Limoniter**, a text and hex editor with its own 6502 assembler and an Atari 2600 built in, so F9 runs any example at once. You don't need Limoniter to use it, though: the examples are plain 6502 source.

## Who it's for

Someone who can already program, and knows a little 6502: what `LDA`, `STA`, a branch and an index register are. If you've written for a Commodore 64, a BBC Micro or an Apple II, you know enough. It isn't a 6502 tutorial; [further reading](17-further-reading.md) has where to find the instructions and their timing.

## What it covers

The machine first, then the frame every program must make, then the **kernel**, the code that draws. Then what there is to draw with: the playfield, the two players, two missiles and the ball, and the trick that makes a six-digit score of them. Then colour on each TV system, sound, input, and the timer that keeps a game's thinking out of the picture's way. Then cartridges bigger than 4K, speed, a small whole game, and releasing it.

## How it was checked

Every hardware fact is checked against a published source, and the source is named where it matters: Steve Wright's *Stella Programmer's Guide* of 1979, which Atari's own programmers worked from; Andrew Towers's notes on the TIA, read from its schematics; Kevin Horton's document on bank switching; and the published 6502 timings. Where sources disagree, both are given.

Every example was assembled by Limoniter, for each TV system, and run:

- on Limoniter's **built-in 2600**, by the test suite, which checks that every frame has 262 lines (or 312), whatever the joysticks do, and then checks the picture itself: that a sprite is at the pixel it was put at, that the score's digits are the score, that a tune's first note is the right pitch;
- in **MAME** (0.242), each NTSC picture compared pixel for pixel with the built-in 2600's, two seconds after it started, except for the paddles' example, which was run with MAME's paddles and looked at.

What hasn't been checked, said plainly:

- **Nothing here has been run on a real 2600.** The two emulators were written separately and agree, but both could share a mistake.
- **Not in Stella**, the best of the 2600's emulators, which wasn't to hand when the guide was written.
- **The PAL and SECAM versions have only been run on the built-in 2600**, and not on a PAL or SECAM TV, so their colours are the published tables' and not our eyes'.
- **Not with DASM.** The source keeps to the syntax DASM takes as far as we know it (`processor`, `seg`, `org`, `rorg`, no local labels, no macros), but only Limoniter's assembler has built it.

If you find something wrong, please report it. As How To Code v7 promised in 1993: "I won't be angry if 100 people point out the same mistake. If no one does and everyone tells me later that they knew - then I will!"

## Free to use: CC0

This guide and its examples are released under **CC0 1.0** (<https://creativecommons.org/publicdomain/zero/1.0/>): given to the public domain, as far as the law allows. Copy it, change it, use the startup and the examples in your own programs, with or without a credit.

## How to read it

Read chapters [3](03-the-machine.md), [4](04-the-frame-and-the-startup.md) and [5](05-the-kernel.md) in order: everything after depends on them. After that, read in any order, though the score ([chapter 8](08-the-six-digit-score.md)) needs the players ([chapter 7](07-players-missiles-and-the-ball.md)), and the game ([chapter 15](15-a-small-whole-game.md)) needs them all.

A few words used throughout:

- **Cycle**: one tick of the processor's clock. Every instruction takes a known number (`NOP` 2, `STA` to the TIA 3, `LDA` from a table 4). There are **76 in a line**.
- **Colour clock**: one tick of the TIA's clock, and one pixel. There are 3 in a cycle, 228 in a line, and 160 of those are seen.
- **The beam**: the TV draws the picture with a moving spot, left to right along each line, and the lines top to bottom. A flat screen doesn't, but the signal it's given still does.
- **The kernel**: the part of a program that runs while the picture is being drawn, and makes it.
- Hexadecimal is written `$F000`, and binary `%10000001`.

Most examples start with a line you can change:

```asm
TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM
```

[Contents](README.md) · [Working with Limoniter ›](02-working-with-limoniter.md)

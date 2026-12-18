# Writing How To Code: the Atari 2600

How the guide is written and its examples tested, for anyone adding to it. Like the rest of the guide, this is CC0. It follows How To Code v8's own rules for the Amiga, made for the 2600.

## What it is

A practical guide to writing 2600 programs that work: a steady picture on every TV, every frame. Every fact in it is checked against a published source, and every example is run before it goes in.

## How it's written

- **Plain, friendly English** (British spelling), short sentences, as if explaining to a capable coder who hasn't met this before. Explain a term the first time it's used. No marketing words.
- **Say why**, not only what.
- **Show the mistake people make**, then the fix.
- **GitHub-flavoured Markdown.** One `#` heading per chapter, numbered (`# 5. The kernel`), with the Back / Contents / Next line under it and at the end; `##` for its sections. Code in fenced blocks marked `asm`, its cycles beside it. Link to other chapters by file name.
- **Credit**: when a section rests on someone's work, name them.
- **Nobody else's text or code is copied**: not a manual's, not a cartridge's. The techniques are everybody's; the words and the code here are our own.

## Accuracy

The sources are in [further reading](17-further-reading.md). The first to look in are Wright's *Stella Programmer's Guide* for what a register does, Towers's *TIA Hardware Notes* for exactly when, Horton's document for bank switching, and Stella's own source for what neither says. Where two disagree, give both. What can be shown on an emulated machine is shown there; what can't be checked is said to be unchecked, or left out. Every web link is fetched before it goes in.

## Examples

In `examples/`, named for their chapter: `ch06_playfield.asm`.

- Each starts with `; machine: atari 2600`, then a comment saying what it shows, its chapter and `CC0`, then `TV equ 0` on a line of its own (the tests set it).
- It's built on `startup.asm` unless it can't be (a bank-switched one brings its own). Don't change `startup.asm` for one example.
- It makes 262 lines on NTSC and 312 on PAL and SECAM, on every frame, whatever the joysticks and switches do.
- Timed code has the cycle each instruction ends on beside it, counted from the `WSYNC`.
- It keeps to syntax DASM takes as well: no local labels, no macros, nothing that's only Limoniter's. Labels are CamelCase; values are CAPITALS.
- Colours by their names from `vcs.asm`, so they're right on each TV.

## Testing an example

Limoniter assembles it from the command line, as F9 does:

    limoniter --assemble examples/ch06_playfield.asm out/ch06.a26 TV=1

`cargo test howtocode_2600` assembles every example for each TV, runs it on the built-in 2600 for 700 frames with the joysticks and switches pushed every way, and counts the lines of every frame. Then it checks each one's picture against its own tables: which pixels are which colour on which line. Add such a test with a new example. Looking at a picture isn't enough: `SetX` was a pixel out at the left edge at first, and looked perfect.

Where MAME is installed, the same tests run the examples there, two seconds each with no window, and compare its picture with the built-in 2600's, pixel for pixel.

`cargo test howtocode_2600 -- --ignored write_the_examples` writes every example's cartridge, for each TV, to `target/howtocode-2600`, to run in an emulator.

The paddles' example can't be tried on the built-in 2600, which has none. In MAME it wants `-joyport1 pad`.

## Chapters

`NN-name.md`, numbered as in `README.md`. A chapter can have pictures, in `images/`, as PNGs no bigger than they need to be, under 100 KB. They're the built-in 2600's own picture, in the shape a TV shows it.

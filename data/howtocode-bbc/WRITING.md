# Writing How To Code: the BBC Micro and the Electron

How the guide is written and its examples tested, for anyone adding to it. Like the rest of the guide, this is CC0. It follows the Atari 2600 guide's rules, made for Acorn's machines.

## What it is

A practical guide to writing programs for the BBC Micro, the Electron and the Master that work on all the machines they say they do. Every fact in it is checked against a published source, and every example is run before it goes in.

## How it's written

- **Plain, friendly English** (British spelling), short sentences, as if explaining to a capable coder who hasn't met this before. Explain a term the first time it's used. No marketing words.
- **Say why**, not only what.
- **Show the mistake people make**, then the fix.
- **The MOS's way first**, then the hardware's, and say what each costs. Say what's different on the Electron in the chapter it matters to.
- **GitHub-flavoured Markdown.** One `#` heading per chapter, numbered (`# 5. The screen's memory`), with the Back / Contents / Next line under it and at the end; `##` for its sections. Code in fenced blocks marked `asm`. Link to other chapters by file name.
- **Credit**: when a section rests on someone's work, name them.
- **Nobody else's text or code is copied**: not a manual's, not a game's, not the MOS's. The techniques are everybody's; the words and the code here are our own.

## Accuracy

The sources are in [further reading](21-further-reading.md). The first to look in are the *Advanced User Guide* for each machine, and Toby Lobster's disassembly of the MOS for what they don't say. Where two disagree, say so. What can't be checked is said to be unchecked, or left out. Every web link is fetched before it goes in.

## Examples

In `examples/`, named for their chapter: `ch06_screen.asm`.

- The first line is a comment that says `BeebAsm`, the file's name and what it shows. The comment ends with the machines it runs on, its chapter and `CC0`. Then `; machine: bbc`, with a semicolon: Limoniter reads it there.
- It starts at `&1900`, has a `GUARD` at the screen's memory, and ends with a `SAVE`, whose name is seven letters at most.
- It keeps its variables in `&70` to `&8F`.
- It leaves the machine as it found it: vectors, events, interrupts, and ESCAPE acknowledged.
- It keeps to what BeebAsm itself takes. Labels are small letters with underlines.

## Testing an example

`cargo test howtocode_bbc` assembles every example as F9 does and runs it on the built-in machines it's for, then checks what it draws, plays, prints or saves against sums of the test's own, and that ESCAPE leaves everything working. The game is played, by a player who catches stars and then one who catches rocks. Add such a test with a new example. Looking at a picture isn't enough.

Acorn's ROMs aren't ours to include, so the tests have an operating system of their own, `src/howtocode_bbc/test_mos.asm` in Limoniter's source. It does what the published guides say each call does, and it has only the calls the examples use. If a new example needs another, write it there from the books, not from what the example seems to want. It has no envelope shapes, one file, and no graphics plotting.

That leaves a gap, and chapter 1 says so to the reader. If you have Acorn's ROMs, run the tests on them too, with `LIMONITER_ACORN_ROMS=folder cargo test howtocode_bbc`.

## Chapters

`NN-name.md`, numbered as in `README.md`. A chapter can have pictures, in `images/`, as PNGs no bigger than they need to be, under 100 KB. They're the built-in machine's own picture, in the shape a TV shows it.

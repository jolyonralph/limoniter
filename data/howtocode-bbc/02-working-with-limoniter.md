# 2. Working with Limoniter

[‹ Introduction](01-introduction.md) · [Contents](README.md) · [The machine and its memory ›](03-the-machine.md)

This chapter is about going from source to a running program with one key. Limoniter has a 6502 assembler and Acorn's machines built in. The one thing it can't give you is Acorn's ROMs.

## Starting

Copy the examples into a folder of your own with **Retro › BBC Micro and Electron › Copy How To Code's BBC Micro examples to a folder…**. The folder opens as a project, with `startup_demo.asm` open: the smallest whole program here.

Or choose **File › New as › BBC Micro game (6502, How To Code)**, which starts a new file with [chapter 19](19-a-small-whole-game.md)'s game and everything it includes, so it needs nothing beside it. The same menu has smaller starts: a BeebAsm program that draws in MODE 2, a sideways ROM, and a Mode 7 page.

**Help › How To Code › The BBC Micro and the Electron** opens this guide.

## The ROMs

The built-in machines need Acorn's ROMs, which are still somebody's property, so Limoniter doesn't come with them. The panel asks for each one the first time: the MOS and BASIC for a BBC Micro, and a DFS if you want real disc commands. You can choose a whole folder at once. Each is checked against the known versions, so you'll be told if you've picked the wrong file.

You don't need a DFS to press F9. Without one, Limoniter reads the disc itself and puts the program in memory.

## Build and run: F9

Press **F9**. Limoniter assembles the source, and if there's a problem, marks the line and stops there. Otherwise it makes a disc with your program on it, starts the machine in a panel beside the source, and runs it. **Retro › Run on** chooses another emulator, if you have one: b2, BeebEm, Elkulator or MAME.

Limoniter knows BBC Micro source by this line, near the top:

```asm
; machine: bbc
```

`; machine: bbc tube` is for a program that runs in the second processor ([chapter 15](15-the-tube.md)).

The panel has a list of machines: **Model B**, **Model A**, **Master 128** and **Electron**. Choose another and the program starts again on it. Do that often. A program that works on all three is a program that doesn't lean on an accident.

The PC's keys are where the BBC Micro's are, so the key to the right of L is `;` and the next is `:`, whatever yours say. F12 is BREAK. **Controls…** puts the joysticks on keys.

## The assembler

The examples are in the dialect of **BeebAsm**, Rich Talbot-Watkins's cross-assembler, which most new BBC Micro programs are written for. Limoniter reads it itself. If you have BeebAsm too, it will build them as they are.

```asm
\ BeebAsm
oswrch = &FFEE              \ a name for a number: no dot

ORG &1900                   \ where the code goes
GUARD &5800                 \ an error if it gets this far

.start                      \ a label has a dot where it's made...
  LDX #0
.next
  LDA message,X             \ ...and none where it's used
  BEQ done
  JSR oswrch
  INX : BNE next            \ a colon goes between two on a line
.done
  RTS
.message
  EQUS "Hello", 13, 10, 0   \ text and bytes
.end

SAVE "HELLO", start, end    \ the file on the disc
```

Hexadecimal is `&FF`, as in BBC BASIC, and binary is `%1010`. `LO()` and `HI()` are the two halves of an address. `EQUB`, `EQUW` and `EQUD` are for 1, 2 and 4 bytes.

Three things in it earn their keep:

- **`FOR` and `NEXT`** repeat what's between them as the program is assembled. With `SIN`, `INT` and the rest of BASIC's functions, a table is three lines.
- **`GUARD`** says where the code must stop. Put one at the screen's address, always. A program that grows into the screen looks like a drawing bug, and you can lose an evening to it.
- **`SAVE`** names the file, what's in it, and where to start. F9's disc has every file you `SAVE`, with a `!BOOT` that runs the first. `PUTBASIC` and `PUTFILE` add others from beside the source.

The first line of each example is a comment that says `BeebAsm`, which is how Limoniter knows the dialect when there's any doubt.

### What's this number?

**Hover** over a call and Limoniter explains it. On `JSR osbyte` it looks back for the number in A, and tells you what that OSBYTE does, what X and Y are for, and what comes back. It knows the vectors, the 6845, the video ULA, both VIAs and the Electron's ULA. There are over a hundred OSBYTEs, and nobody remembers them.

**How many cycles** each instruction takes can be shown at the right of its line: turn on **Cycle counts beside 6502, Z80, 6809 and 68000 code** in Retro › Commodore 64 (it does for every machine). [Chapter 18](18-speed.md) says what they mean here, which on the Electron isn't quite what they say.

## Debugging

Click beside a line's number to put a **breakpoint** there, and press F9. When the program reaches it, it stops, the line is marked, and you can see the registers and memory. **Step** runs one instruction, and **Step over** runs a whole `JSR`. A **watch** on an address stops when something writes to it, which is the quickest way to find out who's treading on your variable.

On a machine with the second processor, the panel shows its registers and memory too. Breakpoints are the main processor's only.

A write to `&FBFF` goes to the Output panel as text, a line at a time: `STA &FBFF` prints without touching the screen. A real machine ignores it, since that's the MOS's ROM.

A trick that needs no debugger at all: change the background colour at the start of a routine, and back at its end. The height of the band on the screen is how long it took. [Chapter 8](08-moving-things.md) uses it.

## Mode 7 pages

**Retro › BBC Micro and Electron › Mode 7 teletext editor** draws teletext pages ([chapter 9](09-mode-7.md)): type on the page, draw with the mouse a sixth of a character at a time, and put colour codes down from a row of buttons. It saves the 1,000 bytes of the screen, for `INCBIN`, or a BASIC program that shows the page.

**Retro › General › Picture converter** turns a picture into any of the other modes.

## Reading other people's programs

**Project › Rebuild a program…** takes a machine code file from a disc or tape image, and makes a project of it: 6502 source with the MOS calls and the hardware named, checked to assemble back to the very same bytes. If you use an AI agent, it can then work through it, naming routines, with Limoniter checking after every round that the bytes are still right and that the screens still match.

There's no better way to find out how a game you remember was done. Keep what you learn, and not what you copy: the techniques are everybody's, and the program is still its author's.

[‹ Introduction](01-introduction.md) · [Contents](README.md) · [The machine and its memory ›](03-the-machine.md)

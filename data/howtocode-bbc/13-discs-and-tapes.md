# 13. Discs and tapes

[‹ Interrupts and timers](12-interrupts-and-timers.md) · [Contents](README.md) · [Sideways ROMs ›](14-sideways-roms.md)

A BBC Micro doesn't care much what its files are on. Tape, disc, a network, a ROM: each is a **filing system**, and each answers the same seven calls. Write for the calls, and your program works on all of them.

## A whole file at once

`OSFILE`, at `&FFDD`, does nearly everything a game needs. A says what to do, and X and Y point at a block of 18 bytes:

| Bytes | |
|---|---|
| 0–1 | address of the name, which ends in 13 |
| 2–5 | the load address |
| 6–9 | the execution address |
| 10–13 | the first byte to save; afterwards, the length |
| 14–17 | the byte after the last one to save |

| A | |
|---|---|
| 0 | save |
| `&FF` | load |
| 5 | look at the catalogue: A comes back 1 for a file, 0 for nothing there |
| 6 | delete |

When it loads, the lowest byte of the execution address is a switch. If it's **0**, the file goes to the load address in the block. If it isn't, it goes where the file itself says. Put a 0 there, always, unless you have a reason.

```asm
.block
  EQUW name
  EQUD &FFFF0000 + count        \ where to
  EQUD 0                        \ and I mean it
  EQUD &FFFF0000 + count        \ for saving: from here
  EQUD &FFFF0000 + count + 1    \ up to, but not including, here
```

Addresses are four bytes long, though the machine has two bytes' worth of memory. The `&FFFF` at the top means *this machine's own memory*, and not a second processor's ([chapter 15](15-the-tube.md)). Without a second processor it makes no difference, so get it right now. You won't notice until somebody who has one tries your game.

**The MOS writes its answers into the block.** Use the same block twice, and the second time it has the file's length where your start address was. Copy it somewhere each time, and let the copy be spoiled.

## Byte by byte

For anything longer than memory, or that you want piece by piece, open the file. `OSFIND` (`&FFCE`) with A = `&40` opens it to read, `&80` to write and `&C0` for both, and gives you a **handle** in A. Then, with the handle in Y:

| | | |
|---|---|---|
| `OSBGET` | `&FFD7` | the next byte, in A; carry is set at the end of the file |
| `OSBPUT` | `&FFD4` | writes A |
| `OSGBPB` | `&FFD1` | many bytes at once |
| `OSARGS` | `&FFDA` | where you are in it, and how long it is |

And `OSFIND` with A = 0 closes it. Always close it. The last piece of what you wrote is still in memory until you do.

## When it goes wrong

The disc isn't in. The file isn't there. The disc's full, or it can't be written to. The MOS tells you about each of these with a `BRK`, which goes through **BRKV** to whoever is looking after errors. That's BASIC. The message appears in the middle of your game, and the game is over.

A program that reads files needs a handler:

```asm
.start
  TSX : STX stack               \ remember where the stack was
  ...                           \ and point BRKV at failed
  LDA #&FF : JSR file
  JMP loaded
.failed
  LDX stack : TXS               \ forget everything the MOS was in the middle of
  LDY #0 : LDA (error),Y        \ the error's number
```

You can't return from an error, only go somewhere. The stack still has all the MOS's return addresses on it, from however deep it was. Put the stack pointer back and they're gone. Forget to, and you lose a few bytes of stack at each error, and all is well until the tenth.

`ch13_save.asm` does all this. It loads a count from a file, adds one, prints it and saves it. The first time, there's no file, and it copes. Change `count` to a table of high scores, and you have what most games need.

If you only want to know whether a file's there, `OSFILE` with A = 5 is easier than an error. Not on tape, though. A tape has no catalogue to look in, so the tape system does nothing and comes back with A still 5.

## Discs

Acorn's **DFS** keeps up to 31 files on each side of a disc. A name is one letter for a directory, a full stop, and up to seven more characters. `$` is the directory when you don't give one. A side is 40 or 80 tracks of ten sectors, 256 bytes each: 100K or 200K.

The file called **`!BOOT`** is what happens when somebody holds SHIFT and presses BREAK. What happens to it depends on the disc's option, set with `*OPT 4`: 1 loads it, 2 runs it, and 3 takes it as though it had been typed. F9's disc is the third sort, with `*RUN` and your program in it.

While the disc is turning, its interrupts are the non-maskable kind, with their routine at `&D00`. Your own interrupts will be late. Don't load in the middle of a raster effect.

## Tapes

On tape, everything in this chapter still works, slowly: 1200 bits a second is about 100 bytes a second of program, once the gaps are counted. 10K of picture is a minute and a half.

Electrons mostly had tapes. If your game is for the Electron, try it from one. Tape loading uses the memory under `&0E00` that looked free in [chapter 3](03-the-machine.md), and a program can start lower, so things are in different places.

While an Electron is loading from tape, stay out of modes 0 to 3. The ULA keeps the 6502 waiting so long in those that bits can be lost.

## Keep it small

A picture of 20K takes a few seconds from a disc, and more than three minutes from a tape. Packing it costs you an evening, and saves everybody else that time, every time.

[‹ Interrupts and timers](12-interrupts-and-timers.md) · [Contents](README.md) · [Sideways ROMs ›](14-sideways-roms.md)

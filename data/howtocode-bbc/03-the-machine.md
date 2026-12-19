# 3. The machine and its memory

[‹ Working with Limoniter](02-working-with-limoniter.md) · [Contents](README.md) · [The MOS ›](04-the-mos.md)

## Three machines

| | BBC Micro Model B | Electron | Master 128 |
|---|---|---|---|
| Year | 1981 | 1983 | 1986 |
| Processor | 6502, 2 MHz | 6502, 2 MHz in ROM, 1 MHz or less in RAM | 65C12, 2 MHz |
| RAM | 32K | 32K | 128K |
| Screen | 6845 and a video ULA, modes 0 to 7 | one ULA, modes 0 to 6 | as the Model B, with a second screen |
| Sound | SN76489: three tones and noise | one tone | as the Model B |
| Timers, ports | two 6522 VIAs | none | two 6522 VIAs |
| Joysticks | two, analogue | with a Plus 1 | two, analogue |

The **Model A** is a Model B with 16K of RAM and some chips missing. This guide leaves it out from here on.

The Electron is the BBC Micro's little brother: the same BASIC and nearly the same MOS, with almost everything else pressed into a single chip. A program that keeps to the MOS runs on it as it is, but slower. One that touches the hardware needs another version of that part ([chapter 17](17-the-electron.md)).

## Where everything is

The 6502 sees 64K, and every Acorn 8-bit divides it the same way:

| | |
|---|---|
| `&0000`–`&00FF` | zero page: the quickest memory there is |
| `&0100`–`&01FF` | the 6502's stack |
| `&0200`–`&0DFF` | the MOS's and the language's |
| `&0E00`–`&7FFF` | yours, up to the screen, which is at the top |
| `&8000`–`&BFFF` | a sideways ROM: one of up to sixteen, switched in as they're needed |
| `&C000`–`&FFFF` | the MOS |
| `&FC00`–`&FEFF` | the hardware, in a hole in the MOS |

### Zero page

| | |
|---|---|
| `&00`–`&6F` | the language's: BASIC's, usually |
| `&70`–`&8F` | yours, even while BASIC is running |
| `&90`–`&9F` | Econet |
| `&A0`–`&A7` | whoever has the non-maskable interrupt |
| `&A8`–`&AF` | `*` commands, while they run |
| `&B0`–`&CF` | the filing system |
| `&D0`–`&FF` | the MOS |

So there are 32 bytes that nobody else will touch, at `&70`. That's enough for a small game, and all the examples keep to it.

If you need more, take the language's. Your program won't be going back to BASIC in the middle of a game. When it ends it can restart BASIC instead of returning to it. Don't take anything from `&90` up unless you've turned off whatever owns it.

### Pages 1 to &0D

| | |
|---|---|
| `&0100` | the stack |
| `&0200` | vectors ([chapter 4](04-the-mos.md)) and the MOS's variables |
| `&0300` | the screen driver's variables |
| `&0400`–`&07FF` | the language's: 1K more, if you don't need BASIC |
| `&0800` | sound queues, and envelopes 1 to 4 |
| `&0900` | envelopes 5 to 16, or the serial port's or a tape's buffer |
| `&0A00` | the buffer for reading tape or the serial port |
| `&0B00` | what the function keys type |
| `&0C00` | the shapes of characters 224 to 255 |
| `&0D00` | the non-maskable interrupt's routine, then more of the MOS's |

A game can have pages 4 to 7 for nothing. Page `&0B` is safe too if nobody presses a red key, and `&0C` if you don't define characters. Page `&0D` isn't, on a machine with a disc or a network: the disc's interrupt routine goes there.

## PAGE: where programs start

The MOS's own memory ends at `&0E00`, and on a cassette machine that's where programs begin. Sideways ROMs can ask for workspace above it as the machine starts. Acorn's DFS takes enough to move the start to `&1900`, so **`&1900` is where nearly all BBC Micro programs begin**, and where F9 expects yours.

BASIC calls this address PAGE. A machine with more ROMs can have a higher one. Ask, with `OSBYTE &83`, instead of assuming, if your program has to live with other people's ROMs.

The wrong answer to a high PAGE is to load at `&0E00` anyway. That's the disc system's workspace, and you'd be loading over the code that's loading you. Games that need that memory load at `&1900`, and then, when they've finished with the disc for good, copy themselves down.

## HIMEM: where the screen starts

The screen is ordinary RAM, at the top, and how much it takes depends on the mode:

| Mode | Size | Starts at | Left from &1900 |
|---|---|---|---|
| 0, 1, 2 | 20K | `&3000` | 5.75K |
| 3 | 16K | `&4000` | 9.75K |
| 4, 5 | 10K | `&5800` | 15.75K |
| 6 | 8K | `&6000` | 17.75K |
| 7 | 1K | `&7C00` | 24.75K |

Look at the last column before you choose a mode. Mode 2 has sixteen colours, and leaves less than 6K for the whole game. That's why so many BBC Micro games are in mode 5, or change the screen's shape to save some ([chapter 6](06-the-6845-and-the-video-ula.md)).

## Asking the machine

`ch03_machine.asm` says which machine it's on, where its memory starts and ends, and whether there's a second processor:

```asm
  LDA #129 : LDX #0 : LDY #&FF
  JSR osbyte                    \ the answer's in X
```

That's BASIC's `INKEY(-256)`. X comes back as 1 for an Electron, `&FF` for a BBC Micro, `&FE` for the American one and `&FD` for a Master. Test for the one you want to treat differently, and treat everything else as a BBC Micro, so that a machine you've never heard of still has a chance.

There's also `OSBYTE 0`, with X not zero, which gives a version number. It can't tell an Electron from an early BBC Micro: both say 0.

## Slow and fast memory

On the BBC Micro, RAM and ROM run at the full 2 MHz, and drawing the picture costs nothing: the video hardware reads memory in the half of each cycle when the 6502 isn't looking. Some of the hardware can only keep up with 1 MHz, and the 6502 is held back each time it talks to it. Reading or writing a VIA takes one or two more cycles than the book says.

The Electron is another matter, and has [a chapter of its own](17-the-electron.md).

[‹ Working with Limoniter](02-working-with-limoniter.md) · [Contents](README.md) · [The MOS ›](04-the-mos.md)

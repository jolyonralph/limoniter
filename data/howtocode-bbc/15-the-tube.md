# 15. The Tube

[‹ Sideways ROMs](14-sideways-roms.md) · [Contents](README.md) · [The Master ›](16-the-master.md)

On the underside of a BBC Micro there's a socket called the **Tube**. Plug in a second processor, and programs run over there. The BBC Micro is left to look after the keyboard, the screen and the discs. Acorn's first was another 6502, at 3 MHz, with 64K of its own.

To most programs it looks like the same machine, only faster and with more room. A program that keeps to the MOS's calls runs on it unchanged. One that writes to the screen's memory writes to memory that isn't the screen's, and nothing appears.

## What's over there

A 65C02, 64K of RAM, and a small ROM that copies itself into the top of it and gets out of the way. There's no screen, no VIAs, no 6845, and no interrupts but the Tube's own.

| | |
|---|---|
| `&0000`–`&07FF` | zero page, the stack, the vectors and BASIC's, as on the BBC Micro |
| `&0800`–`&F7FF` | yours, or BASIC's if it's running |
| `&F800`–`&FFFF` | the Tube's own MOS |

All the usual addresses are there, `&FFEE` and `&FFF4` and the rest. Each sends its question across and waits for the answer.

## What works

`OSWRCH`, `OSRDCH`, `OSBYTE`, `OSWORD`, `OSCLI` and the calls for files. They're slower than usual, since each byte makes a journey, but printing can overlap: the second processor drops a letter in the Tube and gets on with its work while the BBC Micro draws it.

What doesn't:

- **Looking at the MOS's memory**, or the screen's. `OSWORD 5` reads a byte of the BBC Micro's memory and `OSWORD 6` writes one, with a four-byte address and then the byte. It's slow. It's for the odd byte.
- **Hardware at `&FE00`.** `OSBYTE &96` reads and `&97` writes it, with the last byte of the address in X and the value in Y.
- **Interrupts from the BBC Micro's hardware.** They happen over there. The MOS's events do come across, to `EVNTV` in the second processor.
- **Y, for an `OSBYTE` under `&80`.** It isn't sent.

So a game with fast graphics has two parts: the thinking in the second processor, and a small piece in the BBC Micro that draws. *Elite* was sold in a version like that.

## Which memory?

This is what the four-byte addresses in [chapter 13](13-discs-and-tapes.md) are for:

| Address | |
|---|---|
| `&FFFF3000` | `&3000` in the BBC Micro |
| `&00003000` | `&3000` in the second processor, if there is one |

A disc file has its load address, and those top bytes are part of it. A game that writes to the screen must have `&FFFF` there. Without it, a machine with a second processor loads it into the second processor, and your game draws a beautiful picture that nobody can see. It's the commonest fault in old BBC Micro games: they work until somebody switches the Tube on. F9 sets them right for you.

To find out whether there's a second processor, use `OSBYTE &EA` with X = 0 and Y = `&FF`. X comes back `&FF` if there is, and 0 if not.

`OSBYTE &83` and `&84` still say where your memory starts and ends, and over there it's `&0800` and `&8000`, or more.

## An example

`ch15_tube.asm` counts the prime numbers below 49,152 by crossing out multiples, with a byte for every number. The table alone is 48K. No BBC Micro could hold it.

```asm
; machine: bbc tube

CPU 1                           \ the 65C02's instructions

ORG &0800
```

The first line tells F9 which side to load it on. Switch on **6502 second processor** in the machine's panel, and it prints 5051.

`CPU 1` lets the assembler use what the 65C02 has and the 6502 hasn't. `BRA`, which always branches. `STZ`, which stores a zero. `PHX` and `PLX`, and the same for Y. `INC A`. And `LDA (zp)`, without needing a Y of 0. They save a few bytes everywhere. Don't use them in code for a Model B: it has the older chip, which does something else entirely when it meets them.

## Underneath

Between the two machines there's one chip with four **registers**, at `&FEE0` to `&FEE7` in the BBC Micro and `&FEF8` to `&FEFF` in the second processor. Each has a status byte and a data byte, and each has a job:

| | |
|---|---|
| 1 | characters for the screen, and events |
| 2 | the calls |
| 3 | blocks of data, quickly |
| 4 | interrupts, errors and the start of a block |

You don't need to touch them, and shouldn't while the MOS's Tube code is in charge. Acorn's Application Note 004 describes the whole conversation, byte by byte, if you want to write a second processor's ROM of your own.

The example has been run against a miniature of that conversation written for the tests, which carries characters and nothing more.

[‹ Sideways ROMs](14-sideways-roms.md) · [Contents](README.md) · [The Master ›](16-the-master.md)

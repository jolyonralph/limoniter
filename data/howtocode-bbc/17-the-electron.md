# 17. The Electron

[‹ The Master](16-the-master.md) · [Contents](README.md) · [Speed ›](18-speed.md)

The Electron costs less than a BBC Micro because one chip, its **ULA**, does the work of a board full of them. It's the picture, the sound, the tape, the keyboard, the interrupts and the ROM switching. This chapter is what that changes.

## What it hasn't got

- **Mode 7.** It gives you mode 6.
- **A 6845**, so no registers to change, no narrower screens, and no scrolling sideways by a cell.
- **VIAs**, so no timers.
- **A sound chip.** It has one channel, on or off.
- **Joysticks**, a printer port or a disc drive, without something plugged into the back.

And what it has: the same BASIC, the same calls with the same numbers, the same screen modes from 0 to 6 laid out in the same way, and the same 32K. If you've kept to the MOS, your program runs already.

## Slow memory

This is the one that hurts. The Electron's ROM runs at 2 MHz. Its **RAM runs at 1 MHz**. Your program is in RAM.

Then there's the picture. In modes 0 to 3, the ULA needs the RAM all the time that it's drawing: 40 microseconds of each 64, on 256 lines of the 312. If the 6502 wants a byte from RAM then, **it stops, until the end of the line**.

| | Your program gets |
|---|---|
| BBC Micro, any mode | 2 million cycles a second |
| Electron, modes 4 to 6 | about half of that |
| Electron, modes 0 to 3 | about a quarter |

Hence the rule for Electron games: **mode 4 or mode 5**. Change a game from mode 1 to mode 5, and it gets twice as fast, and has 10K more.

And if you must have mode 1 or 2, do your work while the picture isn't there: in the 56 lines after `OSBYTE 19`.

MOS calls aren't slowed as much, since the MOS is in ROM. Nor is BASIC, which is why BASIC on an Electron isn't as slow as its games suggest.

## The ULA's registers

They're at `&FE00`:

| | |
|---|---|
| `&FE00` | interrupts: which have happened (reading), which are allowed (writing) |
| `&FE02`, `&FE03` | where the screen starts, divided by 2 |
| `&FE04` | tape data |
| `&FE05` | clearing interrupts, and choosing a ROM |
| `&FE06` | the counter: the sound's pitch |
| `&FE07` | the mode, what the counter's for, the tape motor and the CAPS LOCK light |
| `&FE08`–`&FE0F` | the palette |

Nearly all of them can only be written, so you can't read what's there and change a bit of it. Know what belongs in the rest of the byte.

### Scrolling

[Chapter 7](07-hardware-scrolling.md) has it, with code. Up and down by a row is good. Sideways isn't.

### The palette

It's upside down and shuffled. A **0** turns a colour on. In a four-colour mode only two registers matter:

| | Bit 7 | 6 | 5 | 4 | 3 | 2 | 1 | 0 |
|---|---|---|---|---|---|---|---|---|
| `&FE08` | blue 3 | blue 2 | blue 1 | blue 0 | green 3 | green 2 | | |
| `&FE09` | | | green 1 | green 0 | red 3 | red 2 | red 1 | red 0 |

"Blue 3" is the blue part of logical colour 3. Work out the byte with ones for what you want, and `EOR #&FF` at the end. Better still, let `VDU 19` do it, and come here only for changes in the middle of the picture.

Flashing colours are done by the MOS, which changes the palette to and fro. If you set the palette yourself, it may change it back.

### Two interrupts

| Bit of `&FE00` | |
|---|---|
| 2 | the end of the picture, after line 256 |
| 3 | **line 100**, or just before it |

They're there to give the MOS its hundred ticks a second, two a frame. But the second is in the middle of the picture, at a place that never changes, and needs no timer. So you get one change of colour down the screen for nothing. Put yours in `IRQ1V` ([chapter 12](12-interrupts-and-timers.md)), look at `&FE00`, write the palette, and jump on. The MOS clears the interrupt.

`ch17_ula.asm` does it: a cyan sky as far as line 100, and then the sea.

![Cyan above and blue below, on an Electron](images/ula.png)

For a split anywhere else, you start from one of the two and count cycles, which is hard when nobody can say how long an instruction takes.

### Sound

Put the mode times 8, plus 2, in `&FE07`, and the counter makes a note of 1,000,000 ÷ (32 × (n + 1)) Hz, where n is in `&FE06`. Middle C is 118. The lowest is 122 Hz, so there isn't much of a bass.

To stop it, put the mode times 8 in `&FE07`.

## ROMs

The register for choosing a ROM is at `&FE05`, and it has a trick to it. BASIC is in sockets 10 and 11, and the keyboard is where 8 and 9 would be. While one of those four is chosen, the ULA **ignores a request for sockets 0 to 7**. Ask for one of 12 to 15 first:

```asm
\ chooses ROM X
  LDA #12 : STA &F4 : STA &FE05
  STX &F4 : STX &FE05
```

The top half of the same register clears interrupts, so keep it at 0.

## One program for both

Find out which machine it is, as you start:

```asm
  LDA #129 : LDX #0 : LDY #&FF : JSR osbyte
  CPX #1 : BEQ is_electron
```

Then keep the answer, and use it only where it matters: usually one routine for scrolling, and one for colours in the middle of the screen. `ch07_updown.asm` is made like that, and the game in [chapter 19](19-a-small-whole-game.md) doesn't need even that much.

The other way is to assemble two programs from one source, with `IF`:

```asm
ELECTRON = 1
...
IF ELECTRON
  LSR A : STA &FE03
ELSE
  ...
ENDIF
```

It gives you smaller programs, two things to test, and two things to put on the disc.

Whichever you choose, **try it on the Electron from the first day**. A game that's made to fit a BBC Micro's frame won't fit an Electron's, and it's much easier to find out with one monster than with twelve.

[‹ The Master](16-the-master.md) · [Contents](README.md) · [Speed ›](18-speed.md)

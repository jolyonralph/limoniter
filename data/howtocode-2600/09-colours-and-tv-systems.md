# 9. Colours and TV systems

[‹ The six-digit score](08-the-six-digit-score.md) · [Contents](README.md) · [Sound ›](10-sound.md)

There are four colour registers: `COLUP0`, `COLUP1`, `COLUPF`, `COLUBK`. A colour is a byte. The top four bits are the **hue**, and bits 1 to 3 the **brightness**; bit 0 isn't used. So there are 16 hues of 8 brightnesses, and `$4A` is hue 4, brightness 5 of 0 to 7.

Four colours a line, but any four, and different ones on the next line.

[`examples/ch09_colours.asm`](examples/ch09_colours.asm) shows them all at once, with nothing but `COLUBK` and counted cycles:

![All 128 NTSC colours, a hue in each row](images/ch09_colours.png)

## NTSC

128 colours. The *Stella Programmer's Guide* names the hues:

| | | | |
|---|---|---|---|
| `$0x` grey | `$4x` pink | `$8x` blue | `$Cx` green |
| `$1x` gold | `$5x` purple | `$9x` light blue | `$Dx` yellow-green |
| `$2x` orange | `$6x` purple-blue | `$Ax` turquoise | `$Ex` orange-green |
| `$3x` bright orange | `$7x` blue | `$Bx` green-blue | `$Fx` light orange |

Don't trust a name, or a palette in an emulator, too far. NTSC colour depends on the TV's tint, and each emulator has its own idea of it. Pick colours that still work when they're a little off, and never tell two things apart by neighbouring hues alone.

## PAL

The same 4 bits and 3, with the hues in a different order, and hues 0, 1, 14 and 15 all grey. That leaves **104** different colours: 12 hues of 8, and 8 greys. An NTSC game run on PAL unchanged has purple grass.

So keep the colours in one place. [`examples/vcs.asm`](examples/vcs.asm) has eleven names, each with its value on each system:

```asm
        if TV == 0
RED             equ     $44
GREEN           equ     $C6
        endif
        if TV == 1
RED             equ     $64
GREEN           equ     $56
        endif
```

## SECAM

The SECAM machine is a PAL one with a different way of making colour. It has **eight**, and takes them from the brightness bits alone. The hue is ignored:

| `$x0` | `$x2` | `$x4` | `$x6` | `$x8` | `$xA` | `$xC` | `$xE` |
|---|---|---|---|---|---|---|---|
| black | blue | red | magenta | green | cyan | yellow | white |

A PAL game's dark blue (`$B0`) is black on it, and its light red is white. Its TV switch is wired to black and white for good, so a game that looks at the switch shows its black-and-white colours there: choose those with this table in mind, and one PAL cartridge does for both.

## Black and white

There's a switch on the front marked COLOR and B·W, and all it does is set a bit for the program to read ([chapter 11](11-input.md)). Games were meant to have a second set of colours, all greys, with enough between them in brightness to play on a black-and-white TV. Few people will mind today if you use it for pausing. But the test itself is a good one: **turn the colour down, and see whether you can still play it**. Some of your players can't tell red from green, either.

## Colour for nothing

Changing a colour costs 5 cycles, or 7 from a table, and looks like more than it is. A sprite with a colour for each row looks hand-painted. A background that gets lighter down the screen has depth. If a kernel has a few cycles left, spend them here.

[‹ The six-digit score](08-the-six-digit-score.md) · [Contents](README.md) · [Sound ›](10-sound.md)

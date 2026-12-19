# 6. The 6845 and the video ULA

[‹ The screen's memory](05-the-screens-memory.md) · [Contents](README.md) · [Hardware scrolling ›](07-hardware-scrolling.md)

Two chips make the BBC Micro's picture. The **6845** counts: it decides when each line starts, when the picture ends, and which address is shown next. The **video ULA** takes the bytes and turns them into colours. This chapter is for the BBC Micro and the Master. The Electron has neither.

## The 6845

It has eighteen registers behind two addresses. Write the register's number to `&FE00`, then its value to `&FE01`:

```asm
  LDA #1  : STA &FE00
  LDA #64 : STA &FE01           \ register 1 = 64
```

An interrupt that uses the 6845 between those two stores will leave your value in the wrong register. If you have such an interrupt, put `SEI` and `CLI` round them.

The MOS can do it for you, and across the Tube too: `VDU 23,0,register,value,0,0,0,0,0,0`.

| Register | Modes 0–2 | 4, 5 | 7 | |
|---|---|---|---|---|
| 0 | 127 | 63 | 63 | length of a line, less 1 |
| 1 | 80 | 40 | 40 | how much of it is shown |
| 2 | 98 | 49 | 51 | where the horizontal sync comes |
| 3 | &28 | &24 | &24 | the syncs' lengths |
| 4 | 38 | 38 | 30 | rows in a whole frame, less 1 |
| 5 | 0 | 0 | 2 | and lines to add to them |
| 6 | 32 | 32 | 25 | rows shown |
| 7 | 35 | 35 | 28 | the row the vertical sync comes at |
| 8 | &01 | &01 | &93 | interlace, and delays |
| 9 | 7 | 7 | 18 | lines in a row, less 1 |
| 10, 11 | &67, 8 | &67, 8 | &72, 19 | the cursor's first and last lines |
| 12, 13 | | | | **where the screen starts** |
| 14, 15 | | | | where the cursor is |
| 16, 17 | | | | the light pen, which can only be read |

(Modes 3 and 6 are like 0 and 4, with 25 rows of ten lines.)

Widths are in the 6845's own characters, each of which is one byte across. In modes 0 to 3 it counts two of them a microsecond, and a line is 128; in modes 4 to 7, one a microsecond, and a line is 64. Either way **a line is 64 microseconds**. The frame is 39 rows of 8, which is 312 lines, and a fiftieth of a second.

Work the vertical sync out from that, because you'll need it in [chapter 12](12-interrupts-and-timers.md). It comes at row 35, and there are 39, so it's 4 rows, or 32 lines, before the top of the next picture. It lasts for 2 lines (the top half of register 3), and the MOS has the VIA interrupt as it ends. So what your program hears as the vertical sync is **30 lines before the top of the next picture**, or 1.9 milliseconds.

(The books say row 34, and so does the MOS's own table. But the MOS adds `*TV`'s setting to it, and one more, so 35 is what the 6845 gets. `*TV 1` makes the sync a row later, and a program that counts lines from it should remember that somebody may have used it.)

### Safe and unsafe

Registers 0, 3, 4, 5, 7 and 9 make the signal a TV locks on to. Change them carelessly and the picture rolls or tears. Nothing is harmed, and a BREAK puts it right. Registers 1, 2, 6, 10 to 15 can be played with freely.

Change them during the vertical sync, or you'll see one torn frame.

## A screen of another shape

This is what registers 1 and 6 are good for. A row of mode 1 is 640 bytes, which is awkward. Show 64 characters instead of 80 and it's 512: exactly two pages, so a row's address is a shift, and a pointer never has to be carried in the middle of a row. And the screen is now 16K, so it can start at `&4000`, and you've gained 4K for your game.

| | Mode 1 | `ch06_screen.asm` |
|---|---|---|
| Register 1 | 80 | 64 |
| Register 2 | 98 | 90: half of what went, to keep it in the middle |
| Registers 12, 13 | `&3000` DIV 8 | `&4000` DIV 8 |
| A row | 640 bytes | 512 |
| In all | 20K | 16K |
| Points | 320 × 256 | 256 × 256 |

![Four coloured stripes, on a narrower screen than usual](images/screen.png)

Many BBC Micro games did this. Once you know, you can see it: they have wide black borders.

The MOS doesn't know you've done it. Its text will come out in the wrong places, so print with your own routine. If you want to scroll such a screen, read about the wrap in [chapter 7](07-hardware-scrolling.md) first.

## Where the screen starts

Registers 12 and 13 have the start of the screen **divided by 8**, high half in 12. For `&5800` that's `&0B00`. Moving it is how the BBC Micro scrolls, and the next chapter is about nothing else.

Mode 7 has a sum of its own: the low half goes in as it is, and the high half is the address's high byte, less `&74`, `EOR &20`. For `&7C00` that's `&28`.

## The video ULA

It has two registers, and both can only be written.

### &FE20: how to read the bytes

| Mode | 0, 3 | 1 | 2 | 4, 6 | 5 | 7 |
|---|---|---|---|---|---|---|
| Value | `&9C` | `&D8` | `&F4` | `&88` | `&C4` | `&4B` |

Bit 0 chooses which of the two each flashing colour is showing, and the MOS turns it over as it flashes. So if you write here, the MOS will write over it within a second, from its own copy. Use `OSBYTE &9A`, with the value in X, which changes both.

### &FE21: the palette

The palette has sixteen entries. Write the entry's number in the top half of the byte, and the colour, `EOR 7`, in the bottom half.

| Colour | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| | black | red | green | yellow | blue | magenta | cyan | white |

8 to 15 flash between one of those and its opposite.

In mode 2, an entry is a logical colour, and that's that. In the other modes there are fewer colours than entries, **and all sixteen must still be right**. The ULA looks colours up with bits 7, 5, 3 and 1 of the byte whatever the mode, so in a four-colour mode only two of the four bits mean anything, and each colour has four entries:

| Logical colour | Its entries |
|---|---|
| 0 | 0, 1, 4, 5 |
| 1 | 2, 3, 6, 7 |
| 2 | 8, 9, 12, 13 |
| 3 | 10, 11, 14, 15 |

In a two-colour mode, colour 0 has entries 0 to 7, and colour 1 has 8 to 15.

Set only one of the four and you get something like a tartan: the right colour on some points, and the old one on others.

For most purposes let the MOS do it, with `VDU 19,l,a,0,0,0`. That can't be used inside an interrupt, but `OSWORD 12` can, with a block of the same five bytes. Write to the hardware when you need it done *now*, which is what [chapter 12](12-interrupts-and-timers.md) does, in the middle of the picture.

Changing the palette is the cheapest effect there is. Sixteen stores can fade a screen, flash it, or make water run, without touching a byte of it.

[‹ The screen's memory](05-the-screens-memory.md) · [Contents](README.md) · [Hardware scrolling ›](07-hardware-scrolling.md)

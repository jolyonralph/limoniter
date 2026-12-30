# 7. The display

[‹ Taking the hardware](06-taking-the-hardware.md) · [Contents](README.md) · [The copper ›](08-the-copper.md)

A picture has four parts: where the monitor's beam goes, the window the picture's in, how its data are fetched, and what kind of pixels they are. `Top` in `start.i` writes all of them for 640x480, and this chapter's about what's in it.

## The kinds of pixel

`BPLCON3`, bits 14 to 12, says which, if bit 0 of `BPLCON0` (**ENBPLCN3**) is set. Without that bit it's planes, as on ECS.

| Value | Kind | A pixel | 640 of them |
|---|---|---|---|
| 0 | Planes | a bit in each of up to 16 | 80 bytes a plane |
| 1 | Hybrid | 24 bits, a byte in each of three planes | 1920 |
| 2 | Chunky | 16 bits | 1280 |
| 3 | PackLut | 32 bits to 4x4 pixels: two pens and a mask | 160 a line, on average |
| 4 | Half 4 | 4 bits, a pen | 320 |
| 5 | Half 8 | 8 bits, a pen | 640 |
| 6 | Half 2 | 2 bits, a pen | 160 |
| 7 | PackHy | 64 bits to 4x4 pixels: two colours of 24 bits and a mask | 320, on average |

For the chunky kinds put 1 in `BPLCON0`'s count of planes, and for hybrid 5. *Hybrid's three are planes 1 (blue), 3 (green) and 5 (red).*

[`examples/ch07_kinds.s`](examples/ch07_kinds.s) shows four of them one above another, changed by the copper.

![Four bands of the same colours, coarse and fine](images/kinds.png)

The first band is Half 8, the second Chunky, the third PackLut (the first band's memory by four, and the mask makes patterns of two pens), and the last Hybrid, with every colour there is.

### The packed kinds

Four lines of the picture come from one row of memory. That's a longword (PackLut) or two (PackHy) for each four pixels across. Of PackLut's:

| Bits | |
|---|---|
| 31–24 | the pen where the mask's bit is 0 |
| 23–16 | the pen where it's 1 |
| 15–0 | the mask: 15 is the top left, 12 the top right, 0 the bottom right |

PackHy has its two colours first, 24 bits each, and then the same mask. A whole 640x480 picture is 76,800 bytes in PackLut and 153,600 in PackHy. That's what they're for: film, one picture after another, from a disk or a CD that can't bring more.

The rows count from the line at which the window opens.

## The window and the fetch

**The window** is where the picture shows. `DIWSTRTX` has its first line in the upper half and its first pixel in the lower, and `DIWSTOPX` the line and the pixel after its last. In these examples it's line 40, pixel 258, to line 520, pixel 898.

**The fetch** is when the data are brought: `DDFSTRT` to `DDFSTOP`. The picture's first pixel shows a fixed time after `DDFSTRT`, and that time depends on the kind:

| Kind | Low resolution | High |
|---|---|---|
| Up to 8 planes | 34 | 18 |
| 9 to 16 planes | 66 | 34 |
| All the others | 40 | 40 |

So `DDFSTRT` is the picture's left edge less that, and `DDFSTOP` is `DDFSTRT` and the picture's width less 32. All are in high resolution pixels of the monitor.

Both registers are written in an odd way, from when they had fewer bits. For a pixel `x` it's `x` over 4, with bit 1 of `x` in bit 15. Pixel 218 is `$8036`:

```asm
	CWORD	DDFSTRT,#(218>>2)|((218&2)<<14)
```

**If the picture's shifted by a few pixels or has rubbish at one edge**, it's nearly always this.

## A line early

Andrea takes what you've written for the display at **pixel 10** of each line. She fetches a line's data on the line before it's shown. So a change on line `v`, after pixel 10 and before `DDFSTRT`, is in what's fetched on `v`, and it shows on `v+1`.

What this means:

- Change things that belong together in one go, early in the line. The copper's fast enough.
- You can't change the kind of pixel, or a scroll, halfway along a line. On older Amigas you could.
- **Colours are different.** They change at once, wherever the beam is.

## Colours

`COLORNW` is 256 longwords from `$DFFC00`, each `$00RRGGBB`. Reading them is at `$DFF800`. The old `COLOR00` to `COLOR31` reach the first 32 in 12 bits.

There are no banks and no halves to write separately. One copper instruction can fill as many as you like.

**BASEN**, bit 6 of `BPLCON3`, lets a picture's pens begin somewhere else in the table: `BPLOFFN` has what's added for the playfields and sprites. Two pictures of 16 colours can then each have their own 16. With BASEN and something in `BPLCON4`'s upper byte, the pens are turned over by that instead (exclusive or), as AA's are.

## Lines sent more than once

A VGA monitor can't show 240 lines. So send each twice: bit 15 of `BPLCON3` (**LINERPTEN**) with bits 8 and 7 saying how many times, less than four: 2 there is twice, 1 three times and 0 four. The copper, the window and the sprites then count lines of the picture and not of the monitor. This is how the 320x240 modes work.

## Scrolling

`BPLxMOD` and the pointers do most of it, as ever: a pointer can start at any longword, and the fetch puts right a start in the middle of one. The rest, less than a longword, is `BPLCON1`'s, in units of two high resolution pixels:

| Kind | Up to (low resolution) |
|---|---|
| Planes, Half 2 | 15 |
| Half 4 | 7 |
| Half 8, PackLut | 3 |
| Chunky | 1 |
| Hybrid, PackHy | 0 |

In high resolution it's half as much. The kinds with none can only move by whole longwords.

When you scroll, fetch one unit more than the window's wide, and take that from the modulo.

## Two playfields, HAM and more planes

These need planes. `BPLCON0`'s count is five bits now, 14 to 12 and then 5 and 4 above them, up to 16. Two playfields can have eight planes each, so 255 colours over 256. HAM is as it was with six planes. With bit 7 set it's HAM8, in which planes 1 and 2 say what to do, or HAM10 if there are ten planes, whose eight others then replace a whole gun.

With one plane and a chunky picture there's a second playfield of another sort: the overlay, in [chapter 10](10-sprites-and-the-overlay.md).

## Your own monitor

Twelve registers say what the beam does. Unlock them, write them, and lock them:

```asm
	move.w	#$0010,BEAMCON0(a5)	; BEAMEN: what was set is let go
	move.l	#909,HTOTALX(a5)	; pixels to a line, less one
	...
	move.w	#$0410,BEAMCON0(a5)	; and BEAMLCK: nobody else can now
```

Three that are known to work here, and what Limoniter's own modes use:

| | 640x480 | 800x560 | 1024x768 |
|---|---|---|---|
| `HTOTALX` | 909 | 1033 | 1323 |
| `HSSTRTX`, `HSSTOPX` | `$48`, `$8C` | `$48`, `$8C` | `$48`, `$B0` |
| `HBSTRTX`, `HBSTOPX` | 24, 258 | 24, 226 | 24, 276 |
| `VTOTAL` | 524 | 591 | 807 |
| `VBSTRT`, `VBSTOP` | 0, 36 | 0, 28 | 0, 36 |
| `VSSTRT`, `VSSTOP` | 10, 12 | 4, 8 | 4, 10 |
| Pixel clock in `BPLCON3` | `$0200` | `$0400` | `$0800` |
| Pixel clock, MHz | 28.6 | 36.0 | 64.0 |
| First pixel, first line | 258, 40 | 226, 28 | 276, 36 |

**The pixel clock is in `BPLCON3`**, so your copper list writes it every frame, beside the kind of pixel. Leave it out and the picture stops being one.

A real monitor can be damaged by the wrong numbers. An emulated one can't, so try them here first.

---

[‹ Taking the hardware](06-taking-the-hardware.md) · [Contents](README.md) · [The copper ›](08-the-copper.md)

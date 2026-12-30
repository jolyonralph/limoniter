# 3. A first program, with the system

[‹ The machine](02-the-machine.md) · [Contents](README.md) · [Drawing and pixels ›](04-drawing-and-pixels.md)

Kickstart 3.3 has seven new screen modes. Its other calls work in them as they always have: windows, menus, text, lines, the lot. So a program that only opens another kind of screen has already been converted.

## The modes

| ID | Size | Colours | Pixels are |
|---|---|---|---|
| `$00AA9000` | 640x480 | 256 | a byte |
| `$00AB9000` | 640x480 | 32,768 | a word |
| `$00AC9000` | 800x560 | 256 | a byte |
| `$00AD9000` | 800x560 | 32,768 | a word |
| `$00AE9000` | 1024x768 | 256 | a byte |
| `$00BA1000` | 320x240 | 256 | a byte |
| `$00BB1000` | 320x240 | 32,768 | a word |

There's no 1024x768 in 32,768 colours. Its lines are too short for the bus to bring 2048 bytes in each.

All need a VGA or a multiscan monitor. And they're **chunky**: a pixel is one number in one place, not a bit in each of eight. That's what [chapter 4](04-drawing-and-pixels.md) is about.

A person can choose one of these in a program's own screen mode requester, as they would any other. That's a better way to get one than putting a number in your program, unless the program only makes sense at one size.

## Opening one

[`examples/ch03_screen.s`](examples/ch03_screen.s) opens a screen of 32,768 colours, draws on it three ways, and waits for a click.

![A sky in many colours, eight blocks and a line of text](images/screen.png)

```asm
	; Version 43 of graphics.library has the new calls.
	move.l	4.w,a6
	lea	GfxName,a1
	moveq	#43,d0
	jsr	_LVOOpenLibrary(a6)
	move.l	d0,GfxBase
	beq	.end
```

Then it asks for the mode, and Intuition for the screen:

```asm
	move.l	GfxBase,a6
	move.l	#MODE,d0
	jsr	_LVOModeNotAvailable(a6)
	tst.l	d0			; 0 says that it's there
	bne	.nomode

	move.l	IntBase,a6
	sub.l	a0,a0
	lea	ScreenTags,a1
	jsr	_LVOOpenScreenTagList(a6)
```

```asm
ScreenTags:
	dc.l	SA_DisplayID,MODE
	dc.l	SA_Width,WIDE,SA_Height,HIGH
	dc.l	SA_Depth,8
	dc.l	SA_Title,Name,SA_ShowTitle,0
	dc.l	SA_Pens,Pens,0
```

**Give `SA_DisplayID` a whole mode.** A mode that isn't there is the commonest reason for `OpenScreen` to fail, so handle that and say so.

## 256 pens, even with 32,768 colours

A screen of 32,768 colours still has 256 pens, so that every old call has something to draw with. Ask for a depth of 8, or of 15, which is taken as the same. What a pen draws is the colour that it has *at that moment*. Change the pen afterwards, and what's drawn stays as it is. On a screen of 256 colours it changes, as on every Amiga before.

That has a use: any number of colours from one pen. And it has a cost: there's no fading a 32K screen by its palette.

For colours without pens there are two new calls:

```asm
	; A block of one colour.
	move.l	#$00FF8020,d4		; red, green and blue
	jsr	_LVOFillRGB(a6)

	; Pixels, three bytes to each, from a picture of your own.
	jsr	_LVOWriteRGBPixels(a6)
```

On a screen of bytes `WriteRGBPixels` finds the nearest pen for each pixel. So one piece of code can show a picture in both, but the finding takes time.

## Depth is never more than 8

`GetBitMapAttr(bitmap, BMA_DEPTH)` says 8 for the 32K screens, and a mode's `MaxDepth` is 8. That's deliberate. Many programs refuse a mode, or make 32K tables on the stack, if they're told 15. The ScreenMode preferences are told 15, so that people see these called true colour.

To know which you have, ask `LockChunky` how many bytes there are to a pixel.

## Being a good neighbour

All the usual rules hold, and two matter more here:

- **Screens can be dragged** down in front of each other. Up to eight AAA screens show at once if their lines are sent the same number of times: 640x480, 800x560 and 1024x768 go together, and 320x240 goes with itself. A chunky screen and a television's can't share the display. The system knows all this. You only have to let it draw.
- **A screen can be larger than the display** and is scrolled by the mouse. Set `SA_AutoScroll`.

And close what you opened, in reverse. The example does that on every way out, with one label to a stage.

---

[‹ The machine](02-the-machine.md) · [Contents](README.md) · [Drawing and pixels ›](04-drawing-and-pixels.md)

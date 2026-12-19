# 9. Mode 7

[‹ Moving things](08-moving-things.md) · [Contents](README.md) · [The keyboard and the joysticks ›](10-the-keyboard-and-joysticks.md)

Mode 7 is teletext: the pages of news and weather that used to come with the television signal. The BBC Micro has the same chip for showing them, the **SAA5050**, and so a full screen of text in eight colours takes 1K. The BBC Micro starts in it.

It's the mode for menus, instructions, adventures and loading screens, and for any program whose memory has run out. The Electron hasn't got it: ask an Electron for mode 7, and you get mode 6.

## A byte is a character

The screen is at `&7C00`: 25 rows of 40, one byte for each character, in the order you read them. After the cells of [chapter 5](05-the-screens-memory.md) it's a relief:

    address = &7C00 + row * 40 + column

You can store straight into it. Three characters have different codes there than they have in ASCII, because teletext put other things in their places. `OSWRCH` changes them for you, and `STA` doesn't:

| To show | Send to `OSWRCH` | Store in memory |
|---|---|---|
| # | `&23` | `&5F` |
| _ | `&5F` | `&60` |
| £ | `&60` | `&23` |

## Colour takes up room

There are only 40 bytes a row, and none to spare for colours. So a colour is a **control code**, which sits on the screen like a letter, shows as a space, and changes everything after it on its row.

| | |
|---|---|
| 129–135 | letters in red, green, yellow, blue, magenta, cyan, white |
| 136, 137 | flashing, steady |
| 140, 141 | normal height, double height |
| 145–151 | **graphics** in the same seven colours |
| 156, 157 | black background, new background |

Every row starts again as white letters on black. That's the thing to remember: a colour lasts to the end of its row and no further. If you want a green page, every one of the 25 rows starts with 130.

A coloured background needs three codes. It's made from the colour the letters have at the time, so choose that, then 157, then choose a colour for the letters that you can read:

```asm
  EQUB 132, 157, 135            \ blue... as the background... and white letters
  EQUS "White on a blue background"
```

That's three columns gone before the first letter. Laying out a Mode 7 page is mostly finding places for the codes to hide. A space between two words is the best one.

### Double height

Code 141 makes letters twice as tall, and they need two rows. Put the **same text on both**, each with its 141. The top row shows the top halves, and the bottom row shows the bottom halves. If only the top halves appear, you've forgotten the second row. If the two rows have different text, you get an impressive mess.

## Graphics

After one of the graphics codes, most characters turn into **blocks**: patterns of six, two across and three down.

|  | |
|---|---|
| 1 | 2 |
| 4 | 8 |
| 16 | 64 |

Add up the ones you want, and add 32. Adding another 128 does no harm, and makes the numbers look less like letters: 255 is all six. (There's no 32 in the table, because the codes in the middle, 64 to 95, are still capital letters. That's useful: you can label a picture without leaving graphics.)

The whole screen is then 80 by 75 blocks, or 78 across, since each row needs a code at its start.

Nobody does this sum by hand for long. Limoniter's **Mode 7 teletext editor** ([chapter 2](02-working-with-limoniter.md)) draws with the mouse, and gives you the 1,000 bytes to `INCBIN`.

There are also codes for separated blocks, for hiding text, and for holding a block on the screen where a control code would leave a gap. The editor has them all, and shows what each does.

## An example

`ch09_mode7.asm` has a double-height heading, a coloured background, a picture in blocks, and a bar that grows. It sets the page up with one table sent to `OSWRCH`, with a macro to keep the table readable:

```asm
MACRO AT column, row
  EQUB 31, column, row
ENDMACRO

  AT 10, 1 : EQUB 141, 131 : EQUS "HOW TO CODE"
  AT 10, 2 : EQUB 141, 131 : EQUS "HOW TO CODE"
```

![A teletext page with a yellow heading, a blue band, a cyan shape and a red bar](images/mode7.png)

The picture and the bar go straight into memory. There's no `AND`, no `OR` and no masks. In Mode 7 a store is a thing on the screen.

## Games in Mode 7

They're rarer than they should be. Moving a 1K screen about costs nothing, so whole screens can be redrawn every frame: 1,000 bytes at 11 cycles each is a quarter of it. Anything that fits a grid works well.

The price is that a thing moves by a character or a block at a time, and that two colours on a row need a column between them.

Scrolling works as in [chapter 7](07-hardware-scrolling.md), except that the 6845 gets the address in its own way for this mode, and the memory goes round at 1K. A row is 40 bytes and the screen is 1,000, so 24 bytes are over, and they come into view as the screen goes round.

[‹ Moving things](08-moving-things.md) · [Contents](README.md) · [The keyboard and the joysticks ›](10-the-keyboard-and-joysticks.md)

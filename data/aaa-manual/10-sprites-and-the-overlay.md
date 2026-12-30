# 10. Sprites and the overlay

[‹ The blitter](09-the-blitter.md) · [Contents](README.md) · [Sound ›](11-sound.md)

## Sprites

There are still eight, with two planes each, or fifteen colours to a pair. What's new:

- 32, 64 or 128 pixels wide, or 16 by the old registers;
- pixels as fine as high resolution's, or twice that;
- one can be repeated across the line, up to 64 times, for nothing;
- their positions are whole numbers in whole registers.

[`examples/ch10_sprites.s`](examples/ch10_sprites.s) has one of each.

![A disc, a row of slopes, a block of stripes and a striped band, on a chequer](images/sprites.png)

### In memory

| | 32 wide | 64 | 128 |
|---|---|---|---|
| Position, `SPRxPOSX` | 4 bytes | 8 | 16 |
| Control, `SPRxCTLX` | 4 | 8 | 16 |
| Each line: plane 1, then plane 2 | 4 and 4 | 8 and 8 | 16 and 16 |
| The end: two of nothing | 4 and 4 | 8 and 8 | 16 and 16 |

Position and control are a longword each at the start of their space, and what's after them isn't used.

**Position:** the first line in bits 26 to 16, and the line after the last in bits 10 to 0. Bit 28 makes it 128 wide, and bit 27 makes it 64.

**Control:**

| Bits | |
|---|---|
| 10–0 | the first pixel across, in high resolution |
| 16 | fine pixels |
| 22–17 | how many more times it's shown |
| 23 | on the odd one of a pair: joined, fifteen colours |
| 24 | every other repeat is turned round |
| 25 | shown in the border too |

### Three mistakes

**The width has to be known before the first fetch.** Andrea reads the position by the width that the register has then. So write each `SPRxPOSX` in your copper list, with only the width in it. Without that a wide sprite is read wrongly from its first longword, and you get rubbish.

**Wide ones need an address that's a multiple of 16.** A section begins at a multiple of 8. Ask for 16 bytes more than you need, and round up, as the example does.

**Point all eight somewhere.** The DMA's on for all or none. Those you don't use need a few longwords of zeros.

### Colours

Sprites start at pen 16, both odd and even, four to a pair: 17 to 19 for sprites 0 and 1, 21 to 23 for 2 and 3, and so on. `BPLCON4` or `BPLOFFN` moves them. A joined pair uses 17 to 31, and takes its place from the odd one's setting *(chosen)*.

Limoniter's paint program makes sprites like these from a picture: New picture, Amiga AAA, and one of the sprites there; then File, Export, Amiga sprites.

### In front or behind

`BPLCON2`, as ever. The chunky picture is playfield 1, and the overlay is playfield 2.

A sprite's DMA comes once a line and is shown on the next. So it can't be used twice on the same line by moving it. Lower down it can, by a second position after its first picture, as on every Amiga. For many across, use repeats or the blitter.

## The overlay

A chunky picture can have one plane in front of it, with its own memory: words that scroll over a game, or a panel, without touching the picture below.

1. In `BPLCON0`, set `DUAL` as well.
2. Put its address in the second plane's pointer, `BPL1PTX+4`.
3. Set `OVRLAYEN` in `DMACONX`.
4. Bit 6 of `BPLCON2` puts it in front.

It's drawn in pen 9, or pen 1 with BASEN's offset added.

It's fetched 16 bytes at a time, and each line brings one lot more than it shows. So for 640 pixels a line of it is **96 bytes** and not 80, at an address that's a multiple of 16.

For a strip, turn `OVRLAYEN` on at its first line and off after its last. The example does. The last bits fetched go on showing, so make the last line empty.

*Scrolling it by `BPLCON1` isn't emulated.* Scroll by drawing it, or by its address, 128 pixels at a time.

---

[‹ The blitter](09-the-blitter.md) · [Contents](README.md) · [Sound ›](11-sound.md)

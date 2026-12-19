# 7. Hardware scrolling

[‹ The 6845 and the video ULA](06-the-6845-and-the-video-ula.md) · [Contents](README.md) · [Moving things ›](08-moving-things.md)

Moving a mode 5 screen along by copying it is 10,240 loads and 10,240 stores, and takes more than two whole frames. The BBC Micro can do it with four stores. You don't move the picture. You move where it starts.

## The idea

Registers 12 and 13 of the 6845 hold the address of the top left corner, divided by 8 ([chapter 6](06-the-6845-and-the-video-ula.md)). Add one, and the screen starts one cell further on. Every cell moves left by one. The first cell of each row moves up to the end of the row above.

So three things need doing, each frame:

1. Add 8 to the start address.
2. Give it to the 6845 during the vertical sync.
3. Draw the column that has just appeared on the right, over the cells that left on the other side.

The third is the only real work, and it's 256 bytes and not 10,240. That's what makes a scrolling game possible on a 2 MHz 6502.

| To move the picture | Change the start by |
|---|---|
| left one cell | +8 |
| right one cell | −8 |
| up a row | +640 in modes 0 to 3, +320 in modes 4 to 6 |
| down a row | −640, −320 |

## The wrap

Add 8 often enough and the screen runs off the end of memory, at `&8000`, into a ROM. The hardware takes care of that: when the address goes past `&7FFF`, a circuit takes the size of the screen off it, and the picture carries on from the bottom of the screen's memory.

It has to know how big the screen is. Two bits of the **addressable latch** say so. You write to the latch through `&FE40`, a bit at a time: the bit's number, plus 8 to set it.

| Screen | Modes | Bit 4 | Bit 5 | Write |
|---|---|---|---|---|
| 20K | 0, 1, 2 | 0 | 1 | 4, 13 |
| 16K | 3 | 0 | 0 | 4, 5 |
| 10K | 4, 5 | 1 | 1 | 12, 13 |
| 8K | 6 | 1 | 0 | 12, 5 |

The MOS sets these with the mode, so you only need them if you've made a screen of another shape. The 16K screen of the last chapter wants the 16K setting before it's scrolled.

(If you look this up in the *Advanced User Guide*, you'll find the rows for 20K and 10K the other way round. The table here is what the MOS itself writes.)

Your own code has to do the same wrap. Whenever you work out an address, it can be past the end:

```asm
.wrap
  BPL in_screen                 \ &7F or less at the top: it's still the screen
  SEC : SBC #&28                \ less 10K
.in_screen
  RTS
```

Forget it once, and the game writes into the ROM, which does nothing. A piece of the scenery is missing every few seconds, at a place that moves. If you see that, look for an address that isn't wrapped.

## Sideways

`ch07_sideways.asm` scrolls hills past for ever, at a cell (four points) a frame. Here's all the hardware part:

```asm
  LDA #19 : JSR osbyte                  \ wait for the picture to end
  LDA origin : STA addr
  LDA origin + 1
  LSR A : ROR addr : LSR A : ROR addr : LSR A : ROR addr
  LDX #12 : STX crtc_reg : STA crtc_data
  LDX #13 : STX crtc_reg
  LDA addr : STA crtc_data
```

![Green hills against a blue sky](images/hills.png)

The new column is at the start, plus 312, in each row: 39 cells along. The example draws it straight after moving the screen. There's time: the top of the next picture is 30 lines away, and the column goes down the screen faster than the picture does.

Each step is a whole cell, because that's all that registers 12 and 13 can say. In mode 5 that's 4 points, or 200 points a second, which is fast for scenery. Waiting for two frames between steps halves it, and looks less smooth.

## Up and down

`ch07_updown.asm` goes up a row at a time, which is +320 in mode 4. The row that leaves the top is, in memory, the same 320 bytes as the one that comes in at the bottom. So draw the new row first, over the old one, and then move the start.

It's what the MOS does when text runs off the bottom of the screen, and why that's so quick.

This one runs on the Electron too. Its ULA has a start address in the same spirit, at `&FE02` and `&FE03`, with two differences:

- it wants the address divided by 2, not 8
- it has no bits for the smallest part of the address, so the start can only be a multiple of 64 bytes.

A row of mode 4 is 320 bytes, which is five 64s, so going up and down is as good as on the BBC Micro. Sideways, 64 bytes is eight cells, or 64 points in mode 4. That's no use for a smooth scroll, and it's why Electron games that go sideways either move the picture the hard way, in a small window, or flip from one screen to the next.

## A score that stays still

The whole screen moves, the score with it. There are three ways out:

- **Draw it again** each frame, in its new place. For a short score that's the simplest.
- **Split the screen**, so that the score is a separate frame as far as the 6845 is concerned, with its own start address. It's called *vertical rupture*, and it means changing registers 4, 6, 7, 12 and 13 twice a frame, at exactly the right lines. It's beyond this guide, and not for a first game.
- **Scroll nothing**, and flip from screen to screen. Plenty of good games did.

## After scrolling

The MOS has its own idea of where the screen starts, and it doesn't know you've moved it. Change mode before you print again.

[‹ The 6845 and the video ULA](06-the-6845-and-the-video-ula.md) · [Contents](README.md) · [Moving things ›](08-moving-things.md)

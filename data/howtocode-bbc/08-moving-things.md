# 8. Moving things

[‹ Hardware scrolling](07-hardware-scrolling.md) · [Contents](README.md) · [Mode 7 ›](09-mode-7.md)

Neither machine has sprites. If something moves, it's because your program took it off the screen and put it back somewhere else. This chapter is how to do that so that nobody sees it being done.

## In step with the picture

The picture is drawn fifty times a second, from the top down, whether your program is ready or not. If you take a ball away and the beam goes past before you've put it back, that picture has no ball in it. Do that now and then, and it flickers.

So wait for the picture to finish, then do your drawing while the beam is on its way back to the top:

```asm
  LDA #19 : JSR osbyte
```

`OSBYTE 19` comes back at the vertical sync. On a BBC Micro you then have 30 lines, or 1.9 milliseconds, until the top of the picture: about 3,800 cycles. On the Electron it's the 56 lines under the picture, or about 3.6 milliseconds, at a slower speed.

That's not all the time you have, though. The beam takes another 16 milliseconds to reach the bottom of the screen. Something two thirds of the way down has nearly 11 milliseconds of it. So **draw things in order, from the top of the screen to the bottom**, and you'll stay ahead of the beam for far longer than those 30 lines.

Waiting each frame also sets the speed. A game with `OSBYTE 19` in its loop runs at the same pace on every machine, as long as it never takes more than a frame. When it does, it misses a vertical sync, and drops straight to half speed.

### How long does it take?

Change the background colour before you start, and change it back when you've finished:

```asm
  LDA #&00 + (1 EOR 7) : STA &FE21      \ red, on a BBC Micro in mode 5
  JSR draw_everything
  LDA #&00 + (0 EOR 7) : STA &FE21      \ black
```

The red band is how long it took. It's only one entry of the palette's four for that colour, so the band is striped, but you can measure it all the same: 8 lines is 1,024 cycles. Leave this in until the game's nearly done. Take it out before you release it.

## EOR: draw it twice and it's gone

Put a shape on the screen with `EOR` instead of `STA`, and the background shows through. Do the same again and the background is back, exactly as it was. The same routine draws and erases, and you don't have to remember what was there.

```asm
  LDA (from),Y
  EOR (addr),Y
  STA (addr),Y
```

Its price is colour. Over an empty background a shape is right. Over something else, the two colours are mixed: yellow (2) over red (1) comes out as 3. For a game on a plain background you'll hardly see it.

It has one firm rule: **each shape must be drawn an even number of times in each place**. Draw one that isn't there, or change where it is between drawing it and erasing it, and you've left a ghost that stays for ever. So erase, *then* move, then draw:

```asm
.frame
  JSR wait_for_sync
  JSR ball                      \ away
  JSR move
  JSR ball                      \ and back
  JMP frame
```

Draw it once before the loop starts, so there's one for the first pass to take away.

## Masks

For a shape with a proper outline over a busy background, use two tables: the shape, and a **mask** with ones where the background should show.

```asm
  LDA (addr),Y
  AND (mask),Y
  ORA (shape),Y
  STA (addr),Y
```

It looks better and costs more. You also have to keep what was underneath and put it back. If several things overlap, take them off in the opposite order to the one you put them on in.

## A point at a time

Bytes are four points wide in mode 5. If you only ever draw at whole bytes, things move in steps of four points, which is fine for something fast and horrible for something slow.

To move by one point, the shape has to be shifted inside its bytes. Doing that as you draw is far too slow. Do it beforehand: keep four copies of each shape, each one point further right, and pick one by X MOD 4.

The copies are a byte wider than the original, because a shape that starts in the middle of a byte ends in the middle of another. An 8-point ball is two bytes, and its shifted copies are three. Four copies of 3 bytes by 8 lines are 96 bytes.

`ch08_ball.asm` makes its copies as it starts, with a few shifts and `AND`s. In a mode 5 byte the two halves shift separately, and the point that falls off the right of each is carried into the next byte:

| | High bits | Low bits |
|---|---|---|
| A byte | 7 6 5 4 | 3 2 1 0 |
| Moved right by one | – 7 6 5 | – 3 2 1 |
| Left over, for the next byte | 4 goes in at 7 | 0 goes in at 3 |

![A white ball](images/ball.png)

Memory is the limit. In mode 5 everything takes four times its size and a bit. A game with a lot of shapes keeps shifted copies of the ones that move smoothly, and lets the others jump.

## Going faster

In the order in which they're worth trying:

1. **Move less.** Things at 25 steps a second, on alternate frames, halve the work. Move the player every frame and the monsters every other.
2. **Draw only what changed.** A thing that's standing still needn't be erased and drawn.
3. **Erase by drawing.** If a shape moves two lines down, leave two empty lines along its top. Drawn with `STA`, it covers its own tail.
4. **Unroll the loop.** [Chapter 18](18-speed.md).
5. **Use two screens**, and draw on the one that isn't showing. On a Master that's [easy](16-the-master.md). On a Model B, two mode 5 screens are 20K, and there isn't much left.

[‹ Hardware scrolling](07-hardware-scrolling.md) · [Contents](README.md) · [Mode 7 ›](09-mode-7.md)

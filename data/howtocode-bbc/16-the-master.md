# 16. The Master

[‹ The Tube](15-the-tube.md) · [Contents](README.md) · [The Electron ›](17-the-electron.md)

The BBC Master 128 of 1986 is a Model B with the things people had been adding to it built in, and 128K of RAM. Nearly every program written for the Model B runs on it. This chapter is what you can use if you know it's there.

`INKEY(-256)`, from [chapter 3](03-the-machine.md), gives `&FD`.

## What's new

- A **65C12**, which has the extra instructions of the last chapter.
- **Shadow memory**: a second 20K at the same addresses as the screen.
- **Sideways RAM**: 64K, as four ROM sockets, 4 to 7.
- **12K for the MOS's own use**, at `&8000` and `&C000`, so that the filing system doesn't take any of yours. PAGE is `&0E00`, even with a disc.
- A clock with a battery, which also remembers settings.

## Modes 128 to 135

Add 128 to a mode's number, and its screen is in shadow memory. The program sees ordinary RAM all the way to `&7FFF`, and 20K modes cost nothing. For a program that draws with the MOS, that's all there is to know: it needs no other change.

## ACCCON

One register, at `&FE34`, says who sees which memory:

| Bit | | When it's 1 |
|---|---|---|
| 0 | D | the **picture** comes from shadow memory |
| 1 | E | the MOS's drawing code uses shadow memory |
| 2 | X | **your program** sees shadow memory at `&3000` to `&7FFF` |
| 3 | Y | 8K of the MOS's own RAM is at `&C000` |

(Bits 4 to 7 are for the co-processor, the cartridges and interrupts. Change only the bits you mean to.)

D and X are separate, and that's the gift. You can show one screen while you draw on the other.

The MOS has calls for them too, and they keep its records straight:

| `OSBYTE` | X | |
|---|---|---|
| 108 | 0, 1 | your program sees main memory, shadow memory |
| 112 | 1, 2 | the MOS draws in main memory, shadow memory |
| 113 | 1, 2 | the picture comes from main memory, shadow memory |

Notice that they don't count alike. With 112 and 113, 0 means "whatever the mode says".

## Two screens

Here's how to have no flicker at all, however long the drawing takes:

1. Draw on the screen that's hidden.
2. Wait for the vertical sync.
3. Show it. The other one is hidden now.
4. Go back to 1.

`ch16_shadow.asm` does it with a band seven rows deep, which takes far too long to draw on a screen in sight.

```asm
.frame
  LDX hidden : JSR select               \ OSBYTE 108
  ...                                   \ draw
  LDA #19 : JSR osbyte
  LDX hidden : INX
  LDA #113 : LDY #0 : JSR osbyte        \ show it
  LDA hidden : EOR #1 : STA hidden
```

![A white band on a black screen](images/shadow.png)

Everybody makes the same mistake with it the first time. To move something, you take it away from where it was. But on *this* screen, it's where it was **two** pictures ago. So keep the old place of everything twice, once for each screen. That's `was` in the example, with two bytes.

Your program must be below `&3000`, or it will vanish from under itself when X changes. The same goes for anything it reads.

Put main memory back before you leave.

## Sideways RAM

Sockets 4 to 7 are 16K each, and are written to as easily as read. Choose one, with `&F4` first ([chapter 14](14-sideways-roms.md)):

```asm
  LDA #4 : STA &F4 : STA &FE30
```

Now `&8000` to `&BFFF` is yours. Somebody may be using one already, though, for a ROM they've loaded. Say in your instructions which you use. Putting things back isn't possible if you've written over them.

A game could have its maps in one, its sprites in another, and its music in a third. A Model B with sideways RAM may have it in other sockets, so let the number be a variable.

## Differences to watch for

- **The instructions the 6502 was never meant to have** do nothing on the 65C12. Some old tricks used them.
- **Timing.** A few instructions take a different number of cycles, so code that counts them needs trying here.
- **The ADC** is at `&FE18`, not `&FEC0`. Use `OSBYTE 128`, and you'll never know.
- **Decimal mode** sets the flags properly here. It doesn't on a 6502, so don't rely on them: test the result with a `CMP`.
- **The MOS's insides have all moved.** A program that jumped into the middle of the Model B's ROM crashes, and deserves to.

[‹ The Tube](15-the-tube.md) · [Contents](README.md) · [The Electron ›](17-the-electron.md)

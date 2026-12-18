# 14. Speed

[‹ Bank switching](13-bank-switching.md) · [Contents](README.md) · [A small whole game ›](15-a-small-whole-game.md)

There are two kinds of fast on the 2600. The game's thinking wants to be short. The kernel wants to be **exact**: a cycle early can be as wrong as a cycle late. This chapter is mostly about the kernel.

## Move the work

The fastest instruction in a kernel is the one that was done before it. In order:

1. **Do it in the blank.** Pointers, positions, colours: anything that's the same all the way down the picture.
2. **Do it on the line before.** Have the values in A, X and Y when the line starts, and store them in 9 cycles.
3. **Do it in the cartridge.** There's 4K of room and 128 bytes of RAM, so spend one to save the other.

## Pages

`LDA table,X` takes 4 cycles, or 5 when table + X is in the next page. `LDA (zp),Y` the same, 5 or 6. A taken branch takes 3, or 4 when it goes to another page. So a kernel that worked yesterday can be a cycle out today because you added a line somewhere above it.

Put timed tables behind an `align 256`, or check that they fit:

```asm
        align   256
Font:
```

Short loops that must be exact, as `SetX`'s is, go near the start of the cartridge, where nothing moves them. The guide's tests check that each example's timed tables and loops are inside a page.

`STA table,X` is always 5. Sometimes that's useful.

## Wasting exactly the right time

| Cycles | |
|---|---|
| 2 | `NOP` |
| 3 | `BIT $80`, or any zero page read that does no harm |
| 4 | `NOP`, `NOP` |
| 5 | `NOP` and `BIT $80` |
| 12 | `JSR` to an `RTS` |
| 5n − 1 | `LDY #n` (2 more), then `DEY`, `BNE` |

## Upside down

Count down, not up. `DEY` sets the flags, so `BPL` can follow it at once; counting up needs a `CPY`, 2 cycles on every line. So sprites are stored **upside down**, the last line first. Nearly all 2600 graphics are, and Limoniter's painter writes them so.

## The cheapest sprite

The one in [chapter 5](05-the-kernel.md) is about 23 cycles: subtract, compare, load, store. Two ways to do better:

**A pointer, and blank lines in the table.** Make the pointer (shape − top), so that `(Pointer),Y` with Y the line reads the right byte at once, and have enough zeros above and below the shape. 8 cycles a sprite with the store; but the zeros take up the cartridge.

**`DCP`.** An undocumented opcode of the 6502, that every 2600's processor has: it decrements a byte and compares A with it, 5 cycles. `LDA #HEIGHT-1`, `DCP Counter`, `BCS` draw. 10 cycles to know whether the sprite is on this line, with Y left free to count the shape. Limoniter's assembler and the built-in 2600 know the undocumented opcodes, as DASM does.

## Sprites, used again

Two players a *line* isn't two a *picture*. Once one has been drawn, it can be moved and drawn again lower down, as something else. [`examples/ch14_zones.asm`](examples/ch14_zones.asm) has **twelve sprites**, two in each of six zones:

![Twelve sprites in six rows](images/ch14_zones.png)

Each zone starts with the same routine:

```asm
        lda     Left,y
        ldx     #0
        jsr     SetX                    ; two lines
        ...
        lda     Right,y
        inx
        jsr     SetX                    ; two more
        ...                             ; the colours, and the low bytes of two pointers
        sta     WSYNC
        sta     HMOVE
```

Six lines between one zone and the next, for anything in any place. That's how invaders, lanes of traffic and shelves of monsters are done. The price is that nothing may cross from one zone to another while those lines go by, unless it's done with an object the zones leave alone.

**Flicker** is the other way. If three things want two players on the same lines, draw a different two each frame. At 30 times a second on an old TV's glow it was bearable; on a flat screen it's less so. Use it for the moments when things cross, not as a plan.

## The order to write it in

Get the kernel right first, with everything in fixed places. It's the part that may turn out to be impossible, and the game has to be what the kernel can draw. Then make it move. Then make it a game.

[‹ Bank switching](13-bank-switching.md) · [Contents](README.md) · [A small whole game ›](15-a-small-whole-game.md)

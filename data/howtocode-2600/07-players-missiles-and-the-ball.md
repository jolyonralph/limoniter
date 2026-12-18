# 7. Players, missiles and the ball

[‹ The playfield](06-the-playfield.md) · [Contents](README.md) · [The six-digit score ›](08-the-six-digit-score.md)

Five things move:

- **two players**, 8 pixels wide, each with its own shape (`GRP0`, `GRP1`) and colour;
- **two missiles**, each a block 1, 2, 4 or 8 pixels wide, in its player's colour, on or off (`ENAM0`, `ENAM1`, bit 1);
- **the ball**, the same, in the playfield's colour (`ENABL`).

None of them has a height, or a Y. Each register holds one line's worth, and is drawn on every line until it's changed. How tall and how far down are the kernel's business ([chapter 5](05-the-kernel.md)).

None of them has an X either, and that's what this chapter is mostly about.

## Where the beam is

To place a player, write anything to `RESP0` **at the moment the beam is where you want it**. The player starts there, and stays there on every line after, until it's moved. There's a register for each: `RESP0`, `RESP1`, `RESM0`, `RESM1`, `RESBL`.

An `STA RESP0` that ends on cycle c puts the player at pixel **3c − 63** (a missile or the ball, 3c − 64). Up to cycle 21, in the blank, it's pixel 3 (or 2) whenever you do it.

A cycle is 3 pixels, so that only reaches every third pixel, and code that waits for any particular cycle is worse: a loop is 5 cycles, 15 pixels. So it's done in two steps. A loop gets the object to within 15 pixels. Then `HMOVE` does the rest.

## HMOVE

Each object has a register for how far it's to move, in its top four bits: `HMP0`, `HMP1`, `HMM0`, `HMM1`, `HMBL`.

| `HMxx` | `$70` | `$60` | … | `$10` | `$00` | `$F0` | `$E0` | … | `$80` |
|---|---|---|---|---|---|---|---|---|---|
| moves | 7 left | 6 left | | 1 left | 0 | 1 right | 2 right | | 8 right |

Plus is left. A write to `HMOVE` moves all five at once. Three rules:

- **Write it straight after a `WSYNC`.** The chip does the moving in the blank. Anywhere else the distances come out wrong. (Programmers have made use of that since: the cycle-74 `HMOVE`, for one. See Towers's notes.)
- **Leave the `HM` registers alone for 24 cycles after.** It's still reading them.
- **It moves things every time.** `HMCLR` sets all five to 0, or write the ones you need.

It also makes the blank 8 pixels longer on that line, so the left edge shows a short black line. Do it on many lines and there's a black **comb** down the side; do it on every line, as some games do, and it's a tidy black border. The examples do it in the vertical blank, where nobody sees.

## SetX

The startup has the two steps as a routine. A is the pixel, and X which object, 0 to 4:

```asm
SetX:
        cpx     #2                      ; a missile or the ball starts a pixel further left than a player does,
        adc     #0                      ; so it's given one more: CPX sets the carry if X is 2 or more
        sec
        sta     WSYNC
Divide:
        sbc     #15                     ; 5 cycles a time round: 15 pixels
        bcs     Divide
        eor     #7                      ; what's left over, -15 to -1, as HMxx wants it: 6 left to 8 right
        asl
        asl
        asl
        asl
        sta     HMP0+$100,x             ; HMP0 again, at an address that takes 5 cycles, not 4
        sta     RESP0,x                 ; the beam is here: so is the object
        sta     WSYNC
        rts
```

It's a beautiful trick, and 2600 programmers have passed it round for years. The loop divides by 15, and each time round takes exactly as long as the beam takes to go 15 pixels. So when the division is done, the beam has arrived. What's left over is what `HMOVE` must do, and one `EOR` turns it into the number `HMxx` wants. `HMP0,X` and `RESP0,X` reach all five objects, because Atari put the registers in the same order.

`HMP0+$100` is `$0120`, and the TIA answers there as well as at `$20` ([chapter 3](03-the-machine.md): few of the address lines are looked at). It isn't in page zero, so the `STA` is 5 cycles instead of 4, and that cycle is what it's for. Without it, an object near the left edge has its `RESP0` written on cycle 22, just as the blank ends, where the chip puts it a pixel away from where the sum says. Cycle 23 is safe. (The first version of this routine didn't have it, and every object in the left 12 pixels was one pixel out. A test found it. The eye hadn't.)

The loop must not cross a page, or it's 6 cycles a time round and everything goes wrong at once. That's why it's in the startup, near the start of the cartridge, where it can't move.

It takes two lines. Place everything, then move everything:

```asm
        lda     Across
        ldx     #0
        jsr     SetX
        lda     BallX
        ldx     #4
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
```

[`examples/ch07_position.asm`](examples/ch07_position.asm) moves all five across the screen under a ruler. The tests put every object at every one of the 160 pixels, and find it there, on the built-in 2600.

![Five bands, each with one object under a ruler](images/ch07_position.png)

## Copies and widths

`NUSIZ0`'s low three bits draw player 0 more than once, or wider:

| Bits 0–2 | Copies | Pixels from the first |
|---|---|---|
| 0 | one | |
| 1 | two, close | 16 |
| 2 | two, medium | 32 |
| 3 | three, close | 16, 32 |
| 4 | two, wide | 64 |
| 5 | one, twice as wide | |
| 6 | three, medium | 32, 64 |
| 7 | one, four times as wide | |

Bits 4 and 5 are the missile's width: 1, 2, 4 or 8. The missile is copied with its player. `NUSIZ1` does the same for player 1.

[`examples/ch07_sizes.asm`](examples/ch07_sizes.asm) shows them all, each drawn as it is and then reflected:

![The letter F for each value of NUSIZ0](images/ch07_sizes.png)

Three copies of one player are three invaders for the price of one. Change `GRP0` between them, and they're three *different* ones: that's [chapter 8](08-the-six-digit-score.md). A player twice or four times as wide starts a pixel later than an ordinary one.

Bit 3 of `REFP0` reflects the player, so a runner's shape does for both directions.

## Who's in front

Player 0 and missile 0, then player 1 and missile 1, then the playfield and ball, then the background. With bit 2 of `CTRLPF` set, the playfield and ball come first.

## Collisions

While it draws, the TIA notes every two things that cover the same pixel. There's a latch for each of the 15 pairs, two to a register, in bits 7 and 6:

| Register | Bit 7 | Bit 6 |
|---|---|---|
| `CXM0P` | missile 0 and player 1 | missile 0 and player 0 |
| `CXM1P` | missile 1 and player 0 | missile 1 and player 1 |
| `CXP0FB` | player 0 and the playfield | player 0 and the ball |
| `CXP1FB` | player 1 and the playfield | player 1 and the ball |
| `CXM0FB` | missile 0 and the playfield | missile 0 and the ball |
| `CXM1FB` | missile 1 and the playfield | missile 1 and the ball |
| `CXBLPF` | the ball and the playfield | |
| `CXPPMM` | the two players | the two missiles |

It's exact, to the pixel, and it costs nothing. `BIT` reads both: bit 7 to N, bit 6 to V. They stay set until a write to `CXCLR`, so clear them once a frame, or once a row, if you need to know which row it was, as the game in [chapter 15](15-a-small-whole-game.md) does.

[`examples/ch07_bounce.asm`](examples/ch07_bounce.asm) bounces a ball off walls and a box with nothing else. A latch says that two things touched, not on which side. So the ball moves across on one frame and down on the next, and whichever it did last is what to turn round:

```asm
Overscan:
        ldx     Axis                    ; which way it last moved: 0 across, 1 down
        bit     CXBLPF
        bmi     Hit                     ; the ball and the playfield
        bit     CXP0FB
        bvc     Missed                  ; player 0 and the ball
Hit:
        lda     Place,x                 ; back to where it was before it moved, which touched nothing,
        sec
        sbc     Step,x
        sta     Place,x
        lda     #0                      ; and the other way from now on
        sec
        sbc     Step,x
        sta     Step,x
```

Putting it back first matters. A ball that only turns round may still be in the wall next frame, turn round again, and stay there buzzing. Everyone writes that bug once.

![A ball, a box and four walls](images/ch07_bounce.png)

[‹ The playfield](06-the-playfield.md) · [Contents](README.md) · [The six-digit score ›](08-the-six-digit-score.md)

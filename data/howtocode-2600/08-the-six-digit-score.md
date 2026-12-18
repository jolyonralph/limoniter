# 8. The six-digit score

[‹ Players, missiles and the ball](07-players-missiles-and-the-ball.md) · [Contents](README.md) · [Colours and TV systems ›](09-colours-and-tv-systems.md)

Two players of 8 pixels, and nearly every 2600 game has six different digits across the top, 48 pixels wide. It's the machine's most famous trick, and it's all in how the chip copies shapes about.

## The idea

Give each player three close copies (`NUSIZ0` and `NUSIZ1` both 3). They're 16 pixels apart. Put player 1 8 pixels after player 0, and its copies fill the gaps:

| Pixels | 0–7 | 8–15 | 16–23 | 24–31 | 32–39 | 40–47 |
|---|---|---|---|---|---|---|
| drawn by | `GRP0` | `GRP1` | `GRP0` | `GRP1` | `GRP0` | `GRP1` |

Six shapes side by side, but only two different ones. To make them all different, each register has to be changed while the other player is being drawn: 8 pixels, **2⅔ cycles**. An `STA` is 3. And there are four digits to change after the first two, with three registers to hold them in.

## Vertical delay to the rescue

[Chapter 5](05-the-kernel.md) had the rule: with `VDELP0` and `VDELP1` on, each player shows its **old** shape, and a write to **one** player's register copies the **other's** new shape to its old one. So the shapes queue up:

| Write | Waiting in `GRP0` | Waiting in `GRP1` | What now shows |
|---|---|---|---|
| digit 1 to `GRP0` | 1 | | |
| digit 2 to `GRP1` | 1 | 2 | player 0: 1 |
| digit 3 to `GRP0` | 3 | 2 | player 1: 2 |
| digit 4 to `GRP1` | 3 | 4 | player 0: 3 |
| digit 5 to `GRP0` | 5 | 4 | player 1: 4 |
| digit 6 to `GRP1` | 5 | 6 | player 0: 5 |
| anything to `GRP0` | | 6 | player 1: 6 |

Three digits are in the chip before the first is drawn. The other three are in A, X and Y, ready to go. The last four writes are then 3 cycles apart, which is 9 pixels against the digits' 8, and with a pixel or two of slack at each end they fit.

## The loop

From [`examples/ch08_score.asm`](examples/ch08_score.asm):

```asm
Line:
        ldy     Row                     ; on the line before: 64
        lda     (Digits),y              ; 69
        sta     GRP0                    ; 72: digit 1 waits in player 0
        sta     WSYNC                   ; 75
        lda     (Digits+2),y            ; 5
        sta     GRP1                    ; 8: digit 2 waits in player 1, and digit 1 shows
        lda     (Digits+4),y            ; 13
        sta     GRP0                    ; 16: digit 3 waits, and digit 2 shows
        lda     (Digits+6),y            ; 21
        sta     Keep                    ; 24
        lda     (Digits+8),y            ; 29
        tax                             ; 31
        lda     (Digits+10),y           ; 36
        tay                             ; 38
        lda     Keep                    ; 41: digits 4, 5 and 6 in A, X and Y
        sta     GRP1                    ; 44: digit 3 shows
        stx     GRP0                    ; 47: digit 4 shows
        sty     GRP1                    ; 50: digit 5 shows
        sta     GRP0                    ; 53: digit 6 shows
        dec     Row                     ; 58
        bpl     Line                    ; 61
```

It uses 75 cycles of 76. There's no room for anything else, and none for a font that crosses a page.

![A score of six digits](images/ch08_score.png)

The four writes happen when they happen, so the digits must be where the writes expect them. Here the first digit can be at **pixel 52, 53, 54 or 55**, and nowhere else. (The tests read all six digits back from the picture at each of the four.) To have the score somewhere else, put delays in front of the four writes.

## The digits' addresses

`(Digits),Y` wants a pointer for each digit. The font starts on a page and has 8 bytes a digit, so the low byte is the digit times 8 and the high byte never changes.

Keep the score in **decimal**, two digits to a byte. Then the top digit times 8 is the byte with its low half cleared, shifted right once, and the bottom one is its low half shifted left three times. `SED` makes `ADC` add in decimal, and the 6507 does that as well as any 6502:

```asm
        sed
        clc
        lda     Score+2
        adc     #1
        sta     Score+2
        lda     Score+1
        adc     #0
        sta     Score+1
        lda     Score
        adc     #0
        sta     Score
        cld
```

Don't forget the `CLD`. Everything else you add will come out very oddly.

## Not only scores

The same loop draws any 48 × N picture: give it six pointers into a bitmap. Title screens are made of it.

Mind the end of it. After the last line the players must be cleared, and doing it at once (an `LDA` and three stores after cycle 60, then a loop to set up) puts the next `STA WSYNC` right at the end of the line. A cycle or two more and it would wait for the line after, and the whole frame would be 263 lines. Wait for the line to end *first*, and then tidy up.

[‹ Players, missiles and the ball](07-players-missiles-and-the-ball.md) · [Contents](README.md) · [Colours and TV systems ›](09-colours-and-tv-systems.md)

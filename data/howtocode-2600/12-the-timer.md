# 12. The timer and the game's thinking

[‹ Input](11-input.md) · [Contents](README.md) · [Bank switching ›](13-bank-switching.md)

All of a game that isn't drawing has to happen in the 70 lines that aren't seen: moving things, the joysticks, collisions, the score, sound, and working out what the next picture needs. 5,320 cycles on NTSC. It's about 1,500 instructions, and it's enough, if it's the same enough every frame.

## The timer

The RIOT has one, and it's the whole answer. Write a number to one of four addresses, and it counts down:

| | Steps of | The longest |
|---|---|---|
| `TIM1T` | 1 cycle | 255 cycles |
| `TIM8T` | 8 | 2,040: 26 lines |
| `TIM64T` | 64 | 16,320: 214 lines |
| `T1024T` | 1,024 | 261,120: 13 frames |

`INTIM` reads what's left. For the blank and the overscan, `TIM64T` is the one.

When it reaches 0 it stays there for one more step, then goes to 255 and **counts down every cycle**, whatever it was set to. So waiting for it to be 0 works, provided you look often enough:

```asm
Wait:
        lda     INTIM
        bne     Wait
```

The loop is 7 cycles and the 0 lasts 64, so it can't be missed. But if the work took so long that the 0 has been and gone, `INTIM` is racing round from 255, and the loop waits for a 0 that comes by chance. The frame is too long, by an amount that's different every time.

## Choosing the number

The blank is 37 lines: 2,812 cycles. 2,812 / 64 is 43.9. The wait ends soon after the timer gets to 0, and then a `STA WSYNC` finishes the line. So the number has to make 0 arrive **in the line before the one you want, and not near either end of it**, or a few cycles' difference in how the kernel ended will change the count of lines.

The first version of this guide's startup had an overscan whose time ran out too near the edge of a line. Some of the examples were steady at 262, and some were 263, depending on how long their kernels' last instructions took. Now it runs out well inside the 29th line, with a `WSYNC` to finish the thirtieth. **Work it out, then count the lines.**

## Two places to think

| | Good for |
|---|---|
| **Overscan**, after the picture | collisions (they've just been drawn), joysticks, moving, sound |
| **Vertical blank**, before it | what the kernel needs: pointers, `SetX` for every object, `HMOVE` |

That order also means a push on the joystick shows on the very next picture.

## How much is left

Read `INTIM` when the work is done. [`examples/ch12_timer.asm`](examples/ch12_timer.asm) draws it, 4 lines for each 64 cycles:

```asm
        lda     TIMINT                  ; has it run out already? Bit 7 says so
        bmi     Late
        lda     INTIM
        sta     Spare
```

![A green bar, the time left, over red](images/ch12_timer.png)

Hold the button, and it does more work than fits. The frame comes out longer than 262 lines, and a TV would roll.

Put those lines in a game while you write it, and keep the lowest value ever seen. It's the **worst** frame that counts: the one where three things explode, the score carries through all six digits, and a new life begins.

## When it doesn't fit

- **Share it out.** Half the enemies think on even frames, half on odd. At 60 frames a second nobody sees it. `LDA Frames`, `LSR`, `BCS`.
- **Put it in tables** ([chapter 14](14-speed.md)).
- **Use the spare lines.** A gap between two parts of the picture is 76 cycles a line.
- **Blank a whole picture**, between levels, for the big jobs. Keep the syncs coming: run the frame as ever with nothing in it.

[‹ Input](11-input.md) · [Contents](README.md) · [Bank switching ›](13-bank-switching.md)

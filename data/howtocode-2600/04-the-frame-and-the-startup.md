# 4. The frame and the startup

[‹ The machine](03-the-machine.md) · [Contents](README.md) · [The kernel ›](05-the-kernel.md)

On most machines the hardware keeps the TV happy, and a program can ignore it. On the 2600, the TIA makes the start of each *line*, and nothing makes the start of each *picture*. That's the program's job: it counts the lines, and tells the TV when to go back to the top. Get it wrong and the picture rolls. So it comes before anything else.

## What's in a frame

| | NTSC | PAL and SECAM | What the program does |
|---|---|---|---|
| vertical sync | 3 lines | 3 | `VSYNC` on: the TV starts again at the top |
| vertical blank | 37 | 45 | the picture off, while the beam gets there |
| the picture | 192 | 228 | the kernel |
| overscan | 30 | 36 | the picture off: most TVs hide these lines |
| **all of it** | **262** | **312** | |
| frames a second | 60 | 50 | |

Those are the *Stella Programmer's Guide*'s figures. (It counts NTSC's first two rows as 40, and PAL's as 48.) The picture's height is only advice: the TV sees 262 lines, and where a program turns the picture on and off among them is its own affair. The total isn't advice. Modern TVs are fussier than old ones about it, and so are capture boxes: make 262 or 312, the same number on every frame.

The 70 NTSC lines that aren't seen are the only time there is to think: 70 × 76 is 5,320 cycles, 60 times a second. While the picture's on, the processor is drawing it.

## The startup

Most of the examples include one small file, [`examples/startup.asm`](examples/startup.asm), which makes the frame and calls four routines of yours:

| | When | How long it has |
|---|---|---|
| `Init` | once, at the start | as long as it likes |
| `Blank` | each frame, above the picture | up to about 2,700 cycles on NTSC |
| `Kernel` | the picture | exactly 192 lines |
| `Overscan` | each frame, below the picture | up to about 2,100 cycles on NTSC |

Here it is, a piece at a time.

### Clearing up

```asm
Reset:
        sei
        cld                             ; decimal mode is whatever it was at power-on
        ldx     #$FF
        txs                             ; the stack at the top of RAM, $FF down
        inx                             ; X = 0
        txa
Clear:
        sta     $00,x                   ; the TIA's registers, and the RAM at $80-$FF, all to 0
        inx
        bne     Clear
        jsr     Init
```

One loop of 256 writes does both the TIA, from `$00`, and the RAM, to `$FF`. It writes every strobe on the way, `WSYNC` included, which does no harm.

### Vertical sync

```asm
NextFrame:
        lda     #2
        sta     WSYNC                   ; the overscan's last line
        sta     WSYNC
        sta     VSYNC                   ; three lines of vertical sync
        sta     WSYNC
        sta     WSYNC
        sta     WSYNC
        lda     #0
        sta     VSYNC
```

`STA WSYNC` stops the processor until the line ends ([chapter 5](05-the-kernel.md)), so three of them are three lines.

### The blank, by the timer

The vertical blank is 37 lines. They could be counted with 37 `WSYNC`s, but then the code in them would have to be cut into lines. Instead the RIOT's timer is set, the work is done, however long it takes, and then the program waits for the timer:

```asm
        lda     #BLANK_TIME
        sta     TIM64T
        inc     Frames
        jsr     Blank
WaitBlank:
        lda     INTIM
        bne     WaitBlank
        sta     WSYNC
        sta     VBLANK                  ; A is 0: the picture on
        jsr     Kernel                  ; starts at cycle 9 of the first line
```

37 lines are 2,812 cycles, and `TIM64T` counts one for every 64, so it's set to 44: 44 × 64 is 2,816, a little over, and the `WSYNC` tidies up the end. [Chapter 12](12-the-timer.md) has how the value is chosen; it matters that it runs out well inside a line and not at the edge of one.

Overscan is the same, with the picture off (`VBLANK` bit 1 set) first. The value is for 29 lines, and a `WSYNC` counts the thirtieth, so a kernel that comes back a few cycles early or late makes no difference.

`Frames` goes up by 1 each time, and round from 255 to 0. It's the only clock there is, and it's surprising how much of a game can be run from it: `LDA Frames`, `AND #7`, `BNE` does something every eighth frame.

## The smallest program

[`examples/startup_demo.asm`](examples/startup_demo.asm) has nothing to set up and nothing to think about. Its kernel gives each line the next colour:

```asm
Kernel:
        ldx     #192                    ; lines to draw
        ldy     Frames                  ; the first line's colour, so the bands move a line a frame
Line:
        sty     COLUBK
        iny
        sta     WSYNC                   ; wait for this line to end
        dex
        bne     Line
        stx     COLUBK                  ; X is 0: black
        rts
```

![Bands of colour down the screen](images/ch04_startup.png)

Press F9, and that's a 2600 program. Fifteen of its bytes are the picture.

## The vectors

The last bytes of every cartridge are where the processor looks to begin:

```asm
        org     $FFFC
        .word   Reset                   ; where it starts
        .word   Reset                   ; and where BRK goes
```

They also make the file exactly 4,096 bytes long, which it must be.

## NTSC, PAL and SECAM

The examples build for each by changing `TV` at the top. Three things differ.

**The lines**: 262 or 312. The startup keeps the picture 192 lines high on both, and leaves PAL's extra lines black, half above and half below. Many games did exactly that, and on a PAL TV they look a little squat. The alternative is a taller kernel.

**The speed**: 50 frames a second, not 60, so a game that moves things once a frame is 17% slower on PAL. Give it bigger steps, or fractions to its steps. The game in [chapter 15](15-a-small-whole-game.md) changes only its clock.

**The colours** are numbered differently: [chapter 9](09-colours-and-tv-systems.md).

PAL has another trap: a frame with an **odd number of lines can lose its colour** on a PAL TV. (Stella can show it: its "PAL color-loss" setting.) Another reason to count.

## When it goes wrong

- **It rolls, or jumps now and then.** Some frame isn't 262 lines. Stella shows the count. In the built-in 2600, put a breakpoint on the `STA VSYNC` and carry on a few times: the beam's line must be the same each time it stops. Usually the code in `Overscan` sometimes takes too long: [chapter 12](12-the-timer.md).
- **It's steady, but a line too long.** Look for a `STA WSYNC` that comes too late: if the line has ended before the `STA` has, it waits for the end of the *next* one.
- **It works here but not on a real machine.** Something wasn't set before it was used. The startup clears the RAM, but not a Superchip's ([chapter 13](13-bank-switching.md)).

[‹ The machine](03-the-machine.md) · [Contents](README.md) · [The kernel ›](05-the-kernel.md)

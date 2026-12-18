# 11. Input

[‹ Sound](10-sound.md) · [Contents](README.md) · [The timer and the game's thinking ›](12-the-timer.md)

Nothing tells a program that a joystick has moved. It looks, once a frame.

## Joysticks

`SWCHA` has both, a bit for each direction, and **0 is pushed**:

| Bit | 7 | 6 | 5 | 4 | 3 | 2 | 1 | 0 |
|---|---|---|---|---|---|---|---|---|
| | left stick: right | left | down | up | right stick: right | left | down | up |

Shifting left brings them into the carry one at a time, the left player's first, so one loop does both:

```asm
        lda     SWCHA                   ; read once: it could change between two reads
        sta     Stick
        ldx     #0
Player:
        asl     Stick                   ; right
        bcs     NotRight
        inc     Across,x
NotRight:
        asl     Stick                   ; left
        bcs     NotLeft
        dec     Across,x
NotLeft:
```

A real joystick can't push left and right together. A worn one, or a keyboard, can.

## The buttons

They aren't on the RIOT but on the TIA: bit 7 of `INPT4` is the left player's, and of `INPT5` the right's. 0 is pressed.

```asm
        bit     INPT4
        bmi     NotPressed
```

Games that shoot once a press remember last frame's bit and act when it changes. The TIA can also **latch** them: with bit 6 of `VBLANK` set, a press stays there until the bit is cleared, so even a tap between two looks is caught. Don't forget then that your `LDA #2`, `STA VBLANK` clears bit 6.

## The console's switches

`SWCHB`:

| Bit | Switch | |
|---|---|---|
| 0 | RESET | 0 while it's pressed |
| 1 | SELECT | 0 while it's pressed |
| 3 | TV type | 1 colour, 0 black and white |
| 6 | left difficulty | 1 is A, 0 is B |
| 7 | right difficulty | 1 is A, 0 is B |

RESET isn't wired to the processor. It starts a game because the program looks at it, and games should: people press it.

SELECT is held for several frames by even the quickest finger, so act only as it goes down:

```asm
        lda     Switches
        and     #2
        cmp     Before                  ; as it was last frame
        sta     Before                  ; STA leaves the flags alone
        beq     NotSelect               ; the same as before
        cmp     #0
        bne     NotSelect               ; just let go
```

[`examples/ch11_input.asm`](examples/ch11_input.asm) uses every one of these: two players to move, with the difficulty switches making them wide, the TV switch taking the colour away, and SELECT changing their shapes.

## Paddles

A paddle is a knob: a variable resistor that charges a capacitor. Two share a socket, so four can play. There's no number to read. You measure **how long the capacitor takes to charge**:

1. Set bit 7 of `VBLANK`. All four capacitors are emptied, and held so.
2. Clear it, as the picture starts. They begin to charge.
3. On every line, look at bit 7 of `INPT0` (to `INPT3`). It turns from 0 to 1 when that one is full. The line it happens on is the reading.

So the kernel reads the paddles, as if it hadn't enough to do:

```asm
        lda     INPT0                   ; 3
        bmi     Charged                 ; 2 or 3
        sty     Reading                 ; 3: Y is the line
Charged:
```

[`examples/ch11_paddles.asm`](examples/ch11_paddles.asm) is the whole of it. It writes `$82` to `VBLANK` in the overscan, not 2, and the startup's 0 as the picture starts does the rest.

The paddles' buttons are where the joysticks' left and right are, in `SWCHA`: bit 7 the first paddle, 6 the second, 3 and 2 the third and fourth.

The reading shakes by a line or so, on real paddles more than in emulators. Average the last two, or don't move the bat for a change of 1.

**The built-in 2600 has no paddles**: the example runs there, with the bat at the far right. Stella plays them with the mouse. MAME wants to be told there's a pair in the socket: `mame a2600 -joyport1 pad -cart ch11_paddles.a26`.

## Others

The keyboard controller is 12 buttons read by rows: `SWCHA`'s bits are made outputs, by `SWACNT`, to choose the row, and the columns are read from the `INPT`s. The *Stella Programmer's Guide* has it, and the driving controller.

[‹ Sound](10-sound.md) · [Contents](README.md) · [The timer and the game's thinking ›](12-the-timer.md)

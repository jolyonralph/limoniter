# 10. Sound

[‹ Colours and TV systems](09-colours-and-tv-systems.md) · [Contents](README.md) · [Input ›](11-input.md)

The TIA has two sound channels, each with three registers, and each keeps making its sound until it's told to stop.

| | | |
|---|---|---|
| `AUDC0`, `AUDC1` | 0 to 15 | the kind of sound |
| `AUDF0`, `AUDF1` | 0 to 31 | the pitch: the sound's clock is divided by one more than this |
| `AUDV0`, `AUDV1` | 0 to 15 | the volume |

The clock ticks twice a line: about 31,400 times a second on NTSC, and 31,100 on PAL. It's a machine for engines, guns and explosions, and it does those splendidly.

## The sixteen kinds

From the *Stella Programmer's Guide*. "Poly" is a counter that makes a fixed, jumbled pattern: short ones buzz, long ones hiss.

| `AUDC` | | Sounds like |
|---|---|---|
| 0, 11 | always on | nothing |
| 1 | 4-bit poly | a buzzy saw |
| 2 | 4-bit poly, divided by 15 | a low rumble |
| 3 | 5-bit poly into 4-bit poly | an engine |
| 4, 5 | divided by 2 | a pure tone, high |
| 6, 10 | divided by 31 | a low tone |
| 7 | 5-bit poly, divided by 2 | a reedy buzz |
| 8 | 9-bit poly | white noise: explosions, shots |
| 9 | 5-bit poly | buzzy, as 7 |
| 12, 13 | divided by 6 | a pure tone, lower |
| 14 | divided by 93 | a very low tone |
| 15 | 5-bit poly, divided by 6 | a low buzz |

The best way to learn them is to hear them. [`examples/ch10_tones.asm`](examples/ch10_tones.asm) plays any: up and down choose the kind, left and right the pitch.

To stop a channel, **set its volume to 0**. `AUDC` 0 is silent on NTSC and PAL, but Wright warns that on a SECAM machine it leaves "an obnoxious background sound".

## Which notes are in tune

Few. A pure tone (`AUDC` 4) is 15,700 divided by `AUDF` + 1, so there are 32 notes, far apart at the top and not where a piano has them. These are the near ones, on NTSC (a hundred cents is a semitone):

| `AUDF` | `AUDC` 4 | | `AUDC` 12 | |
|---|---|---|---|---|
| 31 | B4 | 11 cents flat | E3 | 13 flat |
| 29 | C5 | right | F3 | 2 flat |
| 27 | C♯5 | 20 sharp | F♯3 | 18 sharp |
| 26 | D5 | 17 flat | G3 | 19 flat |
| 24 | D♯5 | 16 sharp | G♯3 | 14 sharp |
| 23 | E5 | 13 flat | A3 | 15 flat |
| 20 | F♯5 | 18 sharp | B3 | 16 sharp |
| 19 | G5 | 2 sharp | C4 | right |
| 18 | G♯5 | 9 flat | C♯4 | 11 flat |
| 17 | A5 | 15 flat | D4 | 17 flat |
| 15 | B5 | 11 flat | E4 | 13 flat |
| 14 | C6 | right | F4 | 2 flat |
| 13 | C♯6 | 20 sharp | F♯4 | 18 sharp |
| 11 | E6 | 13 flat | A4 | 15 flat |

There's no F (21 and 22 are 37 sharp and 40 flat) and no A♯ worth the name. Twenty cents out is noticeable, and bearable; the trick is to choose a key and a tune that stay off the worst ones. E major's five-note scale (E, F♯, G♯, B, C♯) is all there, which is lucky, because a great many folk tunes use only five notes. PAL's are all about 16 cents lower, so they're in the same tune with each other.

## A tune driver

[`examples/ch10_tune.asm`](examples/ch10_tune.asm) plays *Auld Lang Syne* in two voices. The driver is called once a frame, and is the same for both, with X the channel.

A note is **one byte**: its length in the top three bits and its pitch in the other five. A 0 ends the tune. So the tune is easy to read and write:

```asm
Tunes:
        .byte   2*32+31
        .byte   3*32+23,1*32+23,2*32+23,2*32+18
        .byte   3*32+20,1*32+23,2*32+20,2*32+18
```

Each frame, each voice has one fewer frame left of its note, and if there are none left it fetches the next:

```asm
Voice:
        dec     Left,x
        bne     Playing
Fetch:
        ldy     Next,x                  ; the next note
        lda     Tunes,y
        bne     Note
        lda     Starts,x                ; a 0 ends the tune: round again
        sta     Next,x
        jmp     Fetch
```

Two touches make it music and not a doorbell. Each note gets **quieter** as it goes, a step every four frames. And it's **silent for its last two frames**, or two notes the same would run together into one.

Each voice has `Next`, `Left`, `Pitch` and `Loud`: 8 bytes for two. Both voices must have the same length in all, or they drift apart the second time round. (The tests add them up: 64 quavers each.)

On PAL there are fewer frames a second, so the tune is slower. Make `BEAT` 12 and not 14 there if it matters.

## Sound effects

The same idea with less of it: a counter that goes down each frame, with the volume or pitch made from it. The game's shot ([chapter 15](15-a-small-whole-game.md)) is noise that fades and falls, from one byte:

```asm
        lda     NoiseLeft,x
        sta     AUDV0,x                 ; as loud as there are frames left
        beq     Silent
        dec     NoiseLeft,x
Silent:
```

**Retro › General › Sound effects** makes them by ear, and writes out a player.

With two channels, music and effects must share. The usual answer is to let an effect take the bass's channel while it lasts: skip the two or three writes to the TIA, but keep counting the tune, so it comes back in step.

[‹ Colours and TV systems](09-colours-and-tv-systems.md) · [Contents](README.md) · [Input ›](11-input.md)

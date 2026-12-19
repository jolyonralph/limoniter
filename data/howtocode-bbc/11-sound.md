# 11. Sound

[‹ The keyboard and the joysticks](10-the-keyboard-and-joysticks.md) · [Contents](README.md) · [Interrupts and timers ›](12-interrupts-and-timers.md)

The BBC Micro has a sound chip, the **SN76489**, with three channels of tones and one of noise. The MOS plays it from queues, with envelopes, while your program does something else. For most games, that's all the sound code you'll ever need.

## SOUND, from machine code

`OSWORD 7` takes eight bytes, which are BASIC's four numbers with two bytes each:

```asm
.sound
  EQUW 1                        \ the channel
  EQUW -15 AND &FFFF            \ loudness: 0 to -15, or an envelope, 1 to 4
  EQUW 52                       \ pitch
  EQUW 20                       \ length, in twentieths of a second

  LDX #LO(sound) : LDY #HI(sound)
  LDA #7 : JSR osword
```

**Channel** 0 is noise, and 1 to 3 are tones.

**Pitch** goes up in quarters of a semitone. 52 is middle C, a semitone is 4, and an octave is 48. So the A above middle C is 88.

| C | C# | D | D# | E | F | F# | G | G# | A | A# | B |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 52 | 56 | 60 | 64 | 68 | 72 | 76 | 80 | 84 | 88 | 92 | 96 |

On channel 0, pitch is 0 to 7, and chooses the kind of noise: 0 to 2 are a buzz, high to low, and 4 to 6 are a hiss, high to low. 3 and 7 take their pitch from channel 1.

### The queue

Each channel has a queue of notes. `OSWORD 7` puts one on the end and comes back at once, so a tune plays by itself. But if the queue is **full, it waits**. In the middle of a game, that's a freeze of as long as a note, and nobody will think of blaming the sound.

For effects, add `&10` to the channel number. That empties the queue first, stops what's playing, and starts yours now. An explosion that waits for the last one to finish isn't an explosion.

To see how much room there is before you put a note on a queue, use `OSBYTE 128` with X = `&FA` for channel 1, `&F9` for 2 and `&F8` for 3.

The channel number has two more digits. `&100` waits until another channel has one like it, so that a chord starts together: `&201`, `&202` and `&203` for three. `&1000` makes a note that isn't played, whose length gives the one before it time to die away.

## Envelopes

A note at a steady loudness sounds like a telephone. An **envelope** gives it a shape: how fast it rises, falls and fades, and how its pitch wobbles. `OSWORD 8` takes 14 bytes:

| | | |
|---|---|---|
| 1 | N | which envelope, 1 to 4 |
| 2 | T | length of a step in hundredths of a second, 1 to 127; add 128 for the pitch to change once only |
| 3–5 | PI1–PI3 | change of pitch a step, in three sections, −128 to 127 |
| 6–8 | PN1–PN3 | steps in each section |
| 9 | AA | change of loudness a step as it starts |
| 10 | AD | then, until it reaches ALD |
| 11 | AS | then, while the note lasts |
| 12 | AR | and once it's over |
| 13 | ALA | loudness the first part stops at, 0 to 126 |
| 14 | ALD | and the second |

Loudness counts to 126 here, though the chip only has sixteen steps of it.

`ch11_sound.asm` makes a bell: all the way up in one step, quickly down to 80, slowly down from there, and away. The pitch stays where it is. Then it plays a chord of C, a note at a time. The program has finished and gone long before the tune has.

```asm
.bell
  EQUB 1, 1
  EQUB 0, 0, 0,  0, 0, 0
  EQUB 126, &FC, &FF, &FC       \ 126, -4, -1, -4
  EQUB 126, 80
```

Try it, and change it. That's how envelopes are made by everybody.

## The Electron

The Electron has one channel. Its MOS takes the same calls, and does its best:

- channels 1, 2 and 3 are all the same channel
- channel 0 makes a noise on it
- loudness is on or off, so an envelope changes the pitch and not the shape of the loudness.

So a tune in three parts isn't three parts. Write the tune for one channel, and treat the others as decoration for the BBC Micro.

## The chip by hand

Sometimes the MOS isn't enough: a pitch between its pitches, or music that has to keep time with the picture. Then you talk to the chip.

Every channel has a **loudness**, where 0 is loudest and 15 is silent, the opposite of what you'd think. The tones have a **period** of 10 bits. The note is 4,000,000 ÷ (32 × period) Hz, so middle C, at 262 Hz, is 478.

| First byte | |
|---|---|
| `%1000pppp` | channel 1's period, its low 4 bits |
| `%1001vvvv` | channel 1's loudness |
| `%1010pppp`, `%1011vvvv` | channel 2's |
| `%1100pppp`, `%1101vvvv` | channel 3's |
| `%11100fnn` | noise: f is 1 for a hiss; nn is how high |
| `%1111vvvv` | the noise's loudness |

After a byte with a period's low 4 bits, send another with its high 6. The top bit of that one is 0, which is how the chip knows.

It has no address of its own. It shares the system VIA's port A with the keyboard, and a bit of the latch tells it to listen:

```asm
.chip
  PHP : SEI                     \ the MOS uses the same bus in its interrupts
  LDX #&FF : STX &FE43          \ all of port A out
  STA &FE4F                     \ the byte
  LDX #0 : STX &FE40            \ write enable on
  NOP : NOP : NOP : NOP         \ the chip needs 8 microseconds
  NOP : NOP : NOP : NOP
  LDX #8 : STX &FE40            \ and off
  LDX #&7F : STX &FE43          \ as the MOS leaves it
  PLP
  RTS
```

Miss out the `SEI`, and it'll work for minutes at a time. Then the MOS looks at the keyboard between two of those lines, and a note sticks or a key is pressed that nobody touched.

`ch11_chip.asm` uses it for a siren over a hiss, changing the period every frame.

Music written this way goes in the vertical sync event ([chapter 4](04-the-mos.md)): each frame, take the next few bytes and send them. Keep the MOS's own sounds quiet while you do. It writes to the chip too, whenever one of its notes is playing.

[‹ The keyboard and the joysticks](10-the-keyboard-and-joysticks.md) · [Contents](README.md) · [Interrupts and timers ›](12-interrupts-and-timers.md)

# 10. The keyboard and the joysticks

[‹ Mode 7](09-mode-7.md) · [Contents](README.md) · [Sound ›](11-sound.md)

## Two ways to read a key

There are two questions you can ask, and games need a different one from word processors.

**What has been typed?** `OSRDCH` waits for a key and returns its character. `OSBYTE 129`, which is BASIC's `INKEY`, waits for as long as you say, in hundredths of a second, with the low half in X and the high half in Y. Carry comes back clear with the character in X, or set if nothing came. With X and Y both 0, it doesn't wait at all.

Both take characters from a buffer, and the MOS fills it as keys are pressed, with a delay and then a repeat when one's held down. For a game that's all wrong. Hold a key, and the player moves a step, waits a third of a second, and then starts walking.

**Is this key down now?** That's the question for a game. It's the same call, `OSBYTE 129`, with Y = `&FF` and a negative number in X:

```asm
\ C set if the key with negative INKEY number X is down
.pressed
  LDA #129 : LDY #&FF : JSR osbyte
  CPX #&FF
  RTS
```

It answers at once, about any key, and about as many at the same time as you like to ask. So the player can run and jump.

## The numbers

Each key has an **internal key number**. Turn all its bits over (`EOR &FF`), and you have what to put in X.

| | Number | X | | Number | X |
|---|---|---|---|---|---|
| Z | `&61` | `&9E` | SPACE | `&62` | `&9D` |
| X | `&42` | `&BD` | RETURN | `&49` | `&B6` |
| : | `&48` | `&B7` | SHIFT | `&00` | `&FF` |
| / | `&68` | `&97` | CTRL | `&01` | `&FE` |
| A | `&41` | `&BE` | ← | `&19` | `&E6` |
| S | `&51` | `&AE` | → | `&79` | `&86` |
| P | `&37` | `&C8` | ↑ | `&39` | `&C6` |
| Q | `&10` | `&EF` | ↓ | `&29` | `&D6` |

They're the same on the Electron. Its keyboard is wired in another way entirely, but its MOS gives the same answers to the same numbers.

`ch10_keys.asm` moves a block with eight keys. They're in a table, with how far each one moves it, so adding a key is one more number and no more code.

## Which keys?

**Z, X, : and /** are left, right, up and down in nearly every BBC Micro game, with RETURN or SPACE to fire. Use them. People's fingers know them.

The cursor keys are in two pairs on the BBC Micro, ← and → above ↑ and ↓, and are hard to play with. Offer them, but not as the only choice. A menu that lets people choose their own keys is better than both: `OSBYTE &79` with X = 0 looks for any key that's down, and gives its internal number.

Remember the PC too. Most people will play your game in an emulator, where `:` is wherever the emulator has put it.

## What's left behind

While your game was asking about keys, the MOS was still typing them into its buffer. When the game ends, all those Zs and Xs appear at BASIC's prompt. Empty it as you leave:

```asm
  LDA #21 : LDX #0 : JSR osbyte         \ *FX 21,0
```

And before you wait for "press a key", for the same reason. Otherwise the last key of the game is the one that starts the next.

## ESCAPE and BREAK

ESCAPE sets a flag, as [chapter 4](04-the-mos.md) describes. `OSBYTE 200` with X = 1 and Y = 0 stops it, so that you can use it as a key like any other. With X = 3, memory is cleared as well when somebody presses BREAK.

BREAK itself can't be stopped. It's wired to the 6502's reset.

## Joysticks

The BBC Micro's joysticks are **analogue**. They don't say "left". They say how far left. `OSBYTE 128`, BASIC's `ADVAL`, reads them:

| X | Comes back |
|---|---|
| 0 | bit 0 of X: the first stick's button; bit 1: the second's |
| 1 | the first stick, left and right |
| 2 | the first stick, up and down |
| 3, 4 | the second stick, the same |

For 1 to 4 the answer is 16 bits, with the high half in Y, and that's all you need. The way round surprises people: **255 is left, and 255 is up**. In the middle it's about 128.

About. No two sticks rest in quite the same place, or reach quite as far. So never test for 128:

```asm
  LDA #128 : LDX #1 : JSR osbyte
  CPY #&C0 : BCS left           \ a quarter of the way from one end
  CPY #&40 : BCC right          \ or from the other
```

`ch10_joystick.asm` puts a pointer where the stick is, and changes it while the button is held.

The MOS reads the four channels in turn, all the time, and each takes 10 milliseconds. So with all four on, an answer can be two frames old. `OSBYTE 16` with X = 2 reads the first stick only, and it's twice as fresh.

The **Electron** has no joysticks of its own. A Plus 1 adds them, and the same calls read them.

Without a joystick plugged in, the answers mean nothing, and they can look like somebody leaning on a stick. Don't read it all the time in case there's one there. Ask, or do as the game in [chapter 19](19-a-small-whole-game.md) does: if the fire button starts the game, play it with the joystick.

[‹ Mode 7](09-mode-7.md) · [Contents](README.md) · [Sound ›](11-sound.md)

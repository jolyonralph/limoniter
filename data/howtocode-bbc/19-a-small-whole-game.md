# 19. A small whole game

[‹ Speed](18-speed.md) · [Contents](README.md) · [Releasing ›](20-releasing.md)

**Stardrop** is a whole game: a title, a score, a best score, three lives, sounds, and a speed that creeps up. Stars and rocks fall. Catch the stars in your basket, and keep out of the way of the rocks. It's about 400 lines, `ch19_game.asm`, and the same program runs on the BBC Micro, the Electron and the Master.

Press F9 on it before you read on.

![Stardrop on the BBC Micro: yellow stars and a red rock falling towards a basket](images/game.png)

**Z** and **X** move the basket and **SPACE** starts. Start with a joystick's button, and it's played with the joystick.

## How it's made

- **Mode 5**, for its 10K and four colours, and because the Electron can keep up in it.
- Everything goes by `OSBYTE 19`, so it's the same speed on every machine.
- Keys, sound and text are the MOS's. Only the shapes are drawn by hand. So there isn't a line in it that asks which machine it's on.

That last is the lesson of the whole guide, really. Use the MOS for everything but the part that has to be fast, and find out which part that is.

## The frame

```asm
.frame
  wait for the vertical sync
  for each of the four objects:
    draw it                     \ EOR: that takes it away
    move it
    if it's low enough, is it in the basket?
    draw it
  draw the basket, move it, draw it
  if there are lives left, go back to .frame
```

There's nothing else. The draw, move, draw of [chapter 8](08-moving-things.md), five times over.

## The objects

Each has a column, a line, a fraction of a line, and a kind. They're in four tables of four bytes, in zero page, and X is the number of the object. Compare that with giving each object its own four variables: you'd need four copies of every routine. **Tables, with the object's number in X, are how nearly every 6502 game is written.**

The columns are whole bytes, so shapes need no shifting. Falling is up and down only, and that's smooth by itself.

### Falling by fractions

One line a frame is slow, and two is too fast. So the speed is two bytes, lines and 256ths of a line, and so is each object's place:

```asm
  LDA part,X : CLC : ADC speed : STA part,X
  LDA line,X : ADC speed + 1 : STA line,X
```

The carry from the fractions moves it one more line now and then. Each star you catch adds 16 to the fraction, a sixteenth of a line a frame, so the game gets faster too gradually for you to say when.

### Chance

```asm
.chance_bit
  ASL random : ROL random + 1
  BCC no_tap
  LDA random : EOR #&2D : STA random
.no_tap
```

Sixteen bits go round and round. When a 1 falls off the end, some others are turned over. It goes through all 65,535 numbers before it repeats. The only one it can't do is 0, since 0 would stay 0 for ever, so the start has a bit forced on. It starts from the clock, and it's turned over every frame of the title too. How long you take to press SPACE decides the whole game.

## The collision

An object is two bytes wide and the basket is four. The question is whether they overlap, and it's easiest asked the other way: they *don't* if the object ends before the basket starts, or starts after it ends.

```asm
.near_basket
  LDA column,X : CLC : ADC #1
  CMP basket : BCC not_near
  LDA basket : CLC : ADC #3
  CMP column,X
.not_near
  RTS
```

The answer's in the carry flag. `CMP` leaves it set when the first is as large as the second, so a routine can end with the comparison itself, and the caller follows with `BCS`. All the yes and no routines here do that.

## The score

It's kept in **decimal**: `SED`, add, `CLD`. Each half of a byte is then a digit, and printing is a shift and an `AND`. No dividing by ten. And it's kept in tens, with a 0 printed after it. Nobody minds, and the numbers look bigger.

Never leave decimal mode on while you call the MOS.

## The sounds

A star is a short note, higher as you catch more, and it starts over after sixteen. A rock is a noise. Both have `&10` added to the channel, so they happen at once. On the Electron they come out of its one channel, and since only one thing happens at a time, you'd hardly know.

## How it's been tested

The tests play it. They put a star over the basket and see the score go up by ten. They put a rock there three times and see the game end. They hold Z down and see that the basket stops at the edge. They check that after hundreds of frames the screen still has only what should be there, because a game that draws with `EOR` is always one mistake from a ghost. And it does it on the three machines.

## What you could add

In order of difficulty:

1. A different colour for the background when the score passes 500.
2. A star that's worth fifty, and falls twice as fast. The speed is shared now, so you'll want another table.
3. High scores on the disc, with [chapter 13](13-discs-and-tapes.md)'s code.
4. A joystick that moves faster the further it's pushed.
5. Objects that drift sideways, a point at a time. Now you need shifted shapes.
6. A tune on the title, in the vertical sync event.

By the time you've done the fifth, it's your game and not ours. That's the idea. It's CC0.

[‹ Speed](18-speed.md) · [Contents](README.md) · [Releasing ›](20-releasing.md)

# 4. The MOS

[‹ The machine and its memory](03-the-machine.md) · [Contents](README.md) · [The screen's memory ›](05-the-screens-memory.md)

The **Machine Operating System** is the 16K ROM at the top of memory. It runs the screen, the keyboard, the sound, the clock and the files, and it does so through a handful of calls whose addresses are the same on every Acorn 8-bit.

## The calls

| | Address | |
|---|---|---|
| `OSWRCH` | `&FFEE` | writes the character in A |
| `OSASCI` | `&FFE3` | the same, but 13 starts a new line |
| `OSNEWL` | `&FFE7` | starts a new line |
| `OSRDCH` | `&FFE0` | waits for a key, and gives it in A |
| `OSBYTE` | `&FFF4` | does one of a hundred or more small jobs: which is in A |
| `OSWORD` | `&FFF1` | the same for jobs that need more than two bytes |
| `OSCLI` | `&FFF7` | does a `*` command |
| `OSFILE` | `&FFDD` | loads or saves a whole file ([chapter 13](13-discs-and-tapes.md)) |

There are five more for files, in chapter 13.

`OSWRCH` keeps A, X and Y, so you can use it in a loop without saving anything. The others don't all. If you're not sure, hover over the call.

### OSWRCH is the screen

Everything that happens on the screen can be done by sending bytes to `OSWRCH`. From 32 up they're letters. Below 32 they're commands, which BASIC calls **VDU codes**, and some are followed by more bytes:

| | |
|---|---|
| 12 | clear the screen |
| 17, c | text colour c; 128 + c for the background |
| 19, l, a, 0, 0, 0 | show logical colour l as actual colour a |
| 22, m | change to mode m |
| 23, c, eight bytes | make character c's shape |
| 23, 1, 0, 0, 0, 0, 0, 0, 0, 0 | hide the cursor; 1 in place of the first 0 shows it |
| 31, x, y | move to column x, row y |

So setting up a screen needs no code, only a table, and a loop to send it. `startup_demo.asm` is nothing else:

```asm
.next
  LDA picture,X
  JSR oswrch
  INX
  CPX #picture_end - picture
  BNE next
```

![Three bands of colour and a message](images/startup.png)

Compare the index with the length, as here. Don't end the table with a 0: VDU codes are full of them, and the first one would stop it. Everybody does that once.

### OSBYTE and OSWORD

A says what to do. For `OSBYTE`, X and Y are the numbers it needs, and where the answer comes back. Every `*FX` command is an `OSBYTE`: `*FX 21,0` is A = 21, X = 0. These are the ones you'll use most:

| A | |
|---|---|
| 19 | wait for the vertical sync ([chapter 8](08-moving-things.md)) |
| 21 | empty a buffer: X = 0 is the keyboard's |
| 126 | acknowledge ESCAPE |
| 128 | read the joysticks |
| 129 | read a key, or see if one is down ([chapter 10](10-the-keyboard-and-joysticks.md)) |
| 131, 132 | where memory starts and ends |

`OSWORD` is given the address of a block of bytes in X and Y, low half in X. 7 is `SOUND` and 8 is `ENVELOPE`.

## ESCAPE

When ESCAPE is pressed the MOS sets bit 7 of `&FF`, and leaves the rest to you. That makes it easy to look for:

```asm
  BIT &FF : BMI stop
```

You must also **acknowledge** it, with `OSBYTE 126`. If you don't, the flag stays up, and the next thing to look at it, which may be BASIC after your program has gone, thinks ESCAPE has just been pressed. `OSRDCH` tells you about it by setting the carry flag.

## Vectors

When you call `OSWRCH` at `&FFEE`, what's there is a `JMP` through an address in RAM, at `&20E`. Change the address and every character goes to your routine first. All the calls work that way, and these addresses are the **vectors**:

| | | |
|---|---|---|
| `&202` | BRKV | errors |
| `&204` | IRQ1V | every interrupt ([chapter 12](12-interrupts-and-timers.md)) |
| `&206` | IRQ2V | interrupts the MOS didn't know |
| `&208` | CLIV | `OSCLI` |
| `&20A` | BYTEV | `OSBYTE` |
| `&20C` | WORDV | `OSWORD` |
| `&20E` | WRCHV | `OSWRCH` |
| `&210` | RDCHV | `OSRDCH` |
| `&220` | EVNTV | events |

The rule for all of them is the same. Keep the old address. Put in your own, **with interrupts off** if an interrupt might use the vector while only half of it has changed. Do your work, then jump to the old address. Put it back before you go.

Always call the MOS at its `&FFxx` address, never at the address you found in a vector or in somebody's disassembly. The first is a promise, and the second is an accident that's different on the next machine.

## Events

Interrupts are the hardware's way of getting attention, and chapter 12 is about them. The MOS has a gentler way, called **events**. It deals with the interrupt itself, and then, if you've asked it to, calls your routine.

| | |
|---|---|
| 0 | an output buffer is empty |
| 1 | an input buffer is full |
| 2 | a key has been pressed |
| 3 | the joystick has been read |
| 4 | **the vertical sync: the picture has ended** |
| 5 | the interval timer has reached zero |
| 6 | ESCAPE |

(7, 8 and 9 are the serial port's, the network's and your own.)

`OSBYTE 14` with the number in X turns one on, and `OSBYTE 13` turns it off. Your routine goes in `EVNTV`:

```asm
.handler
  CMP #4 : BNE not_ours         \ which event it is, in A
  INC frames
.not_ours
  JMP (old)
```

That's the heart of `ch04_event.asm`, which counts seconds while the main program does something else entirely.

The rules are strict, because you're inside an interrupt:

- Keep A, X and Y as they were.
- Be quick: no more than about 2 milliseconds.
- Don't turn interrupts on.
- End with `RTS`, or a jump to the old address. Not `RTI`: it's the MOS that was interrupted, and it has to finish.
- Don't call `OSWRCH` or most other calls. The main program might be half way through the same one.

Event 4 is the one that games are built on. Music, timers and colour changes can all live there, and they'll keep going whatever the main program is doing.

## Errors

A `BRK` instruction is an error on an Acorn. It's followed by a number, a message and a zero, and the MOS jumps through BRKV with the address of the number in `&FD` and `&FE`. BASIC's handler prints the message. If your program can cause an error, and anything that touches a disc can, it needs a handler of its own. [Chapter 13](13-discs-and-tapes.md) has one.

[‹ The machine and its memory](03-the-machine.md) · [Contents](README.md) · [The screen's memory ›](05-the-screens-memory.md)

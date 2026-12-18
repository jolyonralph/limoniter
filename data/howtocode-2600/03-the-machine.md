# 3. The machine

[‹ Working with Limoniter](02-working-with-limoniter.md) · [Contents](README.md) · [The frame and the startup ›](04-the-frame-and-the-startup.md)

There are three chips in a 2600, and a slot.

- **The 6507**, the processor: a 6502 in a smaller case.
- **The TIA**, the Television Interface Adaptor: Atari's own chip, which makes the picture and the sound.
- **The RIOT**, a 6532 (RAM, Input/Output, Timer): 128 bytes of RAM, a timer, and the ports the joysticks and switches are on.

What's not there matters more. There's **no screen memory**. The TIA has registers for **one line** of the picture: 20 bits of playfield, two 8-pixel players, two missiles and a ball, and four colours. It draws that line over and over, until the program changes it. To make a picture, the program changes the registers between one line and the next, and often in the middle of one, 192 lines running, 60 times a second.

There's no ROM either: no BASIC, no operating system, no font. The cartridge is all the code there is.

## The processor

The 6507 runs every instruction a 6502 does. It differs in what its case has no pins for:

- **13 address lines, not 16**, so it sees 8K. The top three bits of an address go nowhere: `$1000`, `$3000` and `$F000` are the same byte. Most programmers write `$F000` for the cartridge, as this guide does.
- **No interrupt pins.** `SEI` and `CLI` do nothing useful, and nothing ever interrupts you. Everything is timed by the program.

On NTSC its clock is the TIA's 3.58 MHz divided by 3: **1.19 MHz**. So the processor and the beam keep perfect step: **3 pixels to a cycle, 76 cycles to a line**. That's the number to remember.

## The memory map

| Address | What's there |
|---|---|
| `$0000`–`$002C` | the TIA's registers, for writing |
| `$0000`–`$000D` | the TIA's other registers, for reading: different ones, at the same addresses |
| `$0080`–`$00FF` | the RAM: all of it |
| `$0280`–`$0297` | the RIOT's ports and timer |
| `$F000`–`$FFFF` | the cartridge, 4K |

The TIA and the RAM are both in **page zero**, so `STA COLUBK` is two bytes and 3 cycles, not 4. The whole machine depends on it.

The **stack** is the same 128 bytes again. Only a few address lines say which chip is wanted, so `$0180`–`$01FF`, where a 6502 keeps its stack, is the RAM at `$80`–`$FF`. The stack comes down from `$FF`, your variables go up from `$80`, and nothing tells you when they meet. A `JSR` takes 2 bytes. Keep 8 or so clear.

Registers are write-only or read-only, never both. `INC COLUBK` can't work: it would read a collision register, add 1 and write that. Keep a copy in RAM of anything you need to know again.

## The TIA's registers

The names are Atari's, from the *Stella Programmer's Guide* (Stella was the machine's name inside Atari). [`examples/vcs.asm`](examples/vcs.asm) has them all to include. Bits that aren't listed do nothing.

| Register | | What it does |
|---|---|---|
| `VSYNC` | `$00` | bit 1: vertical sync ([chapter 4](04-the-frame-and-the-startup.md)) |
| `VBLANK` | `$01` | bit 1: the picture off; bit 6: latch the buttons; bit 7: ground the paddles ([chapter 11](11-input.md)) |
| `WSYNC` | `$02` | wait for the line to end ([chapter 5](05-the-kernel.md)) |
| `RSYNC` | `$03` | restart the line: for testing the chip |
| `NUSIZ0`, `NUSIZ1` | `$04`, `$05` | each player's copies and width, and its missile's width ([chapter 7](07-players-missiles-and-the-ball.md)) |
| `COLUP0`, `COLUP1` | `$06`, `$07` | the colour of each player and its missile ([chapter 9](09-colours-and-tv-systems.md)) |
| `COLUPF`, `COLUBK` | `$08`, `$09` | the colour of the playfield and ball, and of the background |
| `CTRLPF` | `$0A` | the playfield mirrored, in two colours, or in front; the ball's width ([chapter 6](06-the-playfield.md)) |
| `REFP0`, `REFP1` | `$0B`, `$0C` | bit 3: the player reflected |
| `PF0`, `PF1`, `PF2` | `$0D`–`$0F` | the playfield |
| `RESP0` … `RESBL` | `$10`–`$14` | put player 0, player 1, missile 0, missile 1 or the ball where the beam is |
| `AUDC0`, `AUDC1` | `$15`, `$16` | each sound channel's kind of sound ([chapter 10](10-sound.md)) |
| `AUDF0`, `AUDF1` | `$17`, `$18` | its pitch |
| `AUDV0`, `AUDV1` | `$19`, `$1A` | its volume |
| `GRP0`, `GRP1` | `$1B`, `$1C` | each player's 8 pixels |
| `ENAM0`, `ENAM1`, `ENABL` | `$1D`–`$1F` | bit 1: the missile, or the ball, on |
| `HMP0` … `HMBL` | `$20`–`$24` | how far `HMOVE` moves each |
| `VDELP0`, `VDELP1`, `VDELBL` | `$25`–`$27` | bit 0: vertical delay ([chapter 5](05-the-kernel.md)) |
| `RESMP0`, `RESMP1` | `$28`, `$29` | bit 1: the missile kept inside its player |
| `HMOVE`, `HMCLR` | `$2A`, `$2B` | move everything by its `HM` register; clear those |
| `CXCLR` | `$2C` | forget the collisions |

`WSYNC`, `RSYNC`, `RESP0` to `RESBL`, `HMOVE`, `HMCLR` and `CXCLR` are **strobes**: it's the writing that does it, and the value doesn't matter. `STA`, `STX` and `STY` are all as good.

Read, the first 14 addresses are the eight collision registers and six inputs. Only bits 7 and 6 mean anything (the others are whatever was last on the bus), which suits `BIT`: it puts bit 7 in the N flag and bit 6 in V.

## The RIOT's

| Register | | What it does |
|---|---|---|
| `SWCHA` | `$0280` | the joysticks |
| `SWACNT` | `$0281` | which of those are outputs: leave it 0 |
| `SWCHB` | `$0282` | the console's switches |
| `INTIM` | `$0284` | the timer, read |
| `TIMINT` | `$0285` | bit 7: the timer has run out |
| `TIM1T`, `TIM8T`, `TIM64T`, `T1024T` | `$0294`–`$0297` | start the timer, counting 1, 8, 64 or 1,024 cycles a step |

These aren't in page zero, so reading one is 4 cycles.

## 128 bytes

It's less than it sounds, and then it's enough. A coordinate is a byte, a score is three, and the kernel wants a handful for itself. Habits that help:

- **Nothing that can be worked out is kept.** A sprite's shape pointer comes from its state.
- **Flags share a byte**, with `BIT` for bits 7 and 6.
- **What's only needed in one part of the frame** shares its bytes with what's only needed in another: the kernel's scratch is the overscan's scratch.
- **Tables are in the cartridge**, where there's 4,096 bytes of room.

When 128 really isn't enough, the cartridge can bring more: [chapter 13](13-bank-switching.md).

## Power on

Nothing is set up. The RAM and the TIA's registers hold anything at all, and so do the stack pointer and the decimal flag. Emulators that start with everything 0 hide the bugs this causes. (Stella can fill the RAM with random values: turn that on.) The startup in [chapter 4](04-the-frame-and-the-startup.md) clears the lot first.

[‹ Working with Limoniter](02-working-with-limoniter.md) · [Contents](README.md) · [The frame and the startup ›](04-the-frame-and-the-startup.md)

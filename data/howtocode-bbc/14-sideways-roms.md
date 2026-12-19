# 14. Sideways ROMs

[‹ Discs and tapes](13-discs-and-tapes.md) · [Contents](README.md) · [The Tube ›](15-the-tube.md)

The 16K at `&8000` isn't one ROM but up to sixteen, one at a time. They're called **sideways** or **paged** ROMs. BASIC is one, and so is the DFS. Yours can be another, with its own `*` commands, there as soon as the machine is switched on, and taking up no RAM.

## The header

The MOS looks at the first few bytes of each socket to see if there's a ROM in it:

| | |
|---|---|
| `&8000` | `JMP` to the language, or three zeros |
| `&8003` | `JMP` to the **service** routine |
| `&8006` | its type: `&82` for a service ROM in 6502 code; `&C2` if it's a language too |
| `&8007` | how far it is from `&8000` to the zero before the copyright |
| `&8008` | a version number |
| `&8009` | its title, then a zero |
| | its version in words (if you like) |
| | a zero, then **`(C)`** and whose it is, then a zero |

If there isn't a zero and `(C)` where the byte at `&8007` says, there's no ROM, as far as the MOS is concerned. It won't say anything. It just won't be there. So let the assembler do the sum:

```asm
  EQUB copyright - &8000
  ...
.copyright
  EQUB 0 : EQUS "(C)2026 How To Code" : EQUB 0
```

## Service calls

When something happens that a ROM might care about, the MOS asks each in turn, from socket 15 down to 0. It calls the service routine with the question in A, the ROM's own socket in X, and something about the question in Y.

| A | |
|---|---|
| 1, 2 | does anybody want memory? |
| 3 | does anybody want to start up? |
| **4** | does anybody know this `*` command? |
| 5 | or this interrupt? |
| 6 | there's been an error |
| 7, 8 | does anybody know this `OSBYTE`, or `OSWORD`? |
| **9** | `*HELP` |

There are more, for discs, networks and other machines.

Two rules, and breaking either upsets every other ROM in the machine:

- **If it isn't yours, return with A, X and Y as they were.**
- **If it is, and nobody else should have it, return with A = 0.**

For `*HELP`, print your line and then leave A alone. The other ROMs have something to say too.

Most of the calls you get aren't for you, so find out fast and get out:

```asm
.service
  CMP #4 : BEQ command
  CMP #9 : BEQ help
  RTS
```

## A command

For service 4, the command is at the address in `&F2`, from the byte Y points at, ending in 13. Compare it with yours, in either case. And look at what comes after it, or `*MACHINERY` will run `*MACHINE`.

`ch14_rom.asm` has one command, which says what kind of machine it's on, and a line for `*HELP`. Press F9, and Limoniter makes the ROM, checks its header and tells you what's wrong with it if anything is, plugs it into a free socket, and types `*HELP`. Then type `*MACHINE`.

## Where can it keep things?

It's a ROM, so it can't have variables inside it. (It will seem to in an emulator with sideways RAM. Then somebody puts it in an EPROM.)

- **`&A8` to `&AF`** are for `*` commands while they run. Anybody's command can use them, so they don't keep.
- The stack.
- For more, ask for memory with service calls 1 and 2 as the machine starts. Every page you take pushes PAGE up for everybody, so take it only if you must.

And if your ROM causes an error, remember that a `BRK` in a ROM has its message in the ROM, and BASIC's handler runs with BASIC paged in. The usual way is to copy the `BRK`, its number and its message to the bottom of the stack at `&100`, and jump there.

## A game in a ROM

Sideways RAM is the more common way to use all this today. Many machines have some: the Master has 64K of it. It's 16K that isn't in the way of the screen, and a game can put code and data there with no header at all, if it does its own paging. Which is two stores:

```asm
  LDA #4 : STA &F4 : STA &FE30
```

`&FE30` chooses the ROM, and `&F4` is where the MOS looks to find out which one it was. **Always write `&F4` first.** If an interrupt comes between the two, the MOS puts back the ROM that `&F4` says when it's finished. The wrong way round, it puts back the old one, and your program carries on in somebody else's ROM.

On the Electron the register is `&FE05` and has a rule of its own: [chapter 17](17-the-electron.md).

[‹ Discs and tapes](13-discs-and-tapes.md) · [Contents](README.md) · [The Tube ›](15-the-tube.md)

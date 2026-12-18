# 13. Bank switching

[‹ The timer and the game's thinking](12-the-timer.md) · [Contents](README.md) · [Speed ›](14-speed.md)

The processor sees 4K of cartridge, and no more. Games bigger than that have **banks** of 4K, with a circuit in the cartridge that chooses which one is seen.

## F8, F6 and F4

Atari's way, and still the commonest. The cartridge watches the address lines, and an access to a particular address, a **hotspot**, switches the bank. Kevin Horton's document has them all:

| | Size | Hotspots |
|---|---|---|
| F8 | 8K, 2 banks | `$FFF8`, `$FFF9` |
| F6 | 16K, 4 banks | `$FFF6` to `$FFF9` |
| F4 | 32K, 8 banks | `$FFF4` to `$FFFB` |

Reading or writing does it, and the value is ignored: the cartridge slot has no wire to say which it is.

**Every byte of the 4K changes at once, including the code that did it.** The processor goes on to the next address, and finds the new bank's byte there. So both banks must have sensible code at the same place:

```asm
        org     $1FE0                   ; bank 0, in the file
        rorg    $FFE0                   ; and where it runs
        sta     BANK1                   ; Start: the 2600 may power up with either bank in view
        jmp     Reset
        sta     BANK0                   ; CallBank0: from here on, bank 0's copy of this runs
        jsr     DrawZero
        sta     BANK1                   ; and from here, bank 1's
        rts
```

The same bytes are at `$FFE0` in bank 1. Code in bank 1 calls `CallBank0`. Its first instruction is fetched from bank 1, the rest from bank 0, and after the last switch, the `RTS` from bank 1 again. Follow it through once with the debugger and it's clear for ever.

[`examples/ch13_f8.asm`](examples/ch13_f8.asm) does this in the middle of every picture: the top digit is drawn by bank 0, and the bottom one by bank 1.

## Every bank needs vectors

A 2600 may start with any bank in view. So **every bank's last four bytes must lead to the same beginning**. Here they all point at `Start`, at the same address in each, which switches to the program's bank and jumps to `Reset`.

Forget it and the game starts in some emulators, and on your own cartridge, and not on somebody else's. Stella can start in a random bank, to find you out.

## The source

`org` is the place in the file, and `rorg` the address. Each bank is `org $1000`, `$2000` and so on, with `rorg $F000`. Labels are the addresses the code runs at. Nothing warns you if you call a label in another bank; you'll just run whatever is at that address in this one. Naming routines for their banks helps.

Keep the kernel, and all it reads, in one bank. Switching takes 4 cycles, and going there and back by a stub 20 or more.

## More RAM: the Superchip

Some of Atari's cartridges have 128 more bytes of RAM, in a chip known as the Superchip. F8, F6 and F4 cartridges with it are called F8SC, F6SC and F4SC. It appears at the bottom of every bank:

| | |
|---|---|
| `$F000`–`$F07F` | **write** here |
| `$F080`–`$F0FF` | **read** here: the same 128 bytes |

Two addresses for one byte, for the same reason: the cartridge can't tell a read from a write by anything else. It has consequences:

- **`INC`, `DEC`, `ASL` and the rest don't work on it.** Load from one, change, store to the other.
- **Never read a write address.** The RAM stores whatever is on the bus. `STA WRITE,X` is safe as long as the sum stays in the page.
- **The first 256 bytes of every bank can't be used for anything else.** Fill them with the same value: that's how Stella, and others, know a Superchip cartridge from an ordinary one. (It looks for the first 128 bytes of each bank being the same as the next 128.)
- **It isn't 0 at power on**, and clearing the console's RAM doesn't clear it.

[`examples/ch13_superchip.asm`](examples/ch13_superchip.asm) keeps a whole scrolling playfield in it, 48 bytes, that the console could hardly have spared. The message is in bank 0, its letters in bank 1, the kernel in bank 3, and bank 2 has room for your game.

![A message in big letters, scrolling](images/ch13_superchip.png)

The scroll is worth reading. A row is six bytes, two of them backwards and two using only half their bits, and moving it one block left is a chain of `ROR` and `ROL` through the carry.

## Other schemes

There have been dozens, most of them one company's own. From Horton's document:

| | Size | |
|---|---|---|
| CV | 2K, with 1K of RAM | CommaVid's: no banks |
| E0 | 8K | Parker Brothers': four 1K windows, the last fixed |
| E7 | 16K, with 2K of RAM | M Network's |
| FA | 12K, with 256 bytes of RAM | CBS's RAM Plus |
| FE | 8K | Activision's: watches the stack, so `JSR` and `RTS` switch by themselves |
| 3F | up to 512K | Tigervision's: 2K windows, switched by writing to `$3F` |
| DPC | 10K | *Pitfall II*'s: a chip that fetches graphics and makes music |

For a new game, use F8, F6 or F4, with the Superchip if you need it. They are the kinds most likely to work everywhere. The built-in 2600 runs those, and FA, E0, E7 and 3F; not CV, FE or DPC.

[‹ The timer and the game's thinking](12-the-timer.md) · [Contents](README.md) · [Speed ›](14-speed.md)

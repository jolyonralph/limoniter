# 2. Working with Limoniter

[‹ Introduction](01-introduction.md) · [Contents](README.md) · [The machine ›](03-the-machine.md)

This chapter is about going from source to a running game with one key. Limoniter has a 6502 assembler and a 2600 of its own, so there's nothing else to install.

## Starting

Copy the examples into a folder of your own with **Retro › Atari 2600 › Copy How To Code's 2600 examples to a folder…**. The folder opens as a project, with `startup_demo.asm` open: the smallest whole program on the guide's startup ([chapter 4](04-the-frame-and-the-startup.md)). Or choose **File › New as › Atari 2600 game (6502, How To Code)**, which starts a new file with [chapter 15](15-a-small-whole-game.md)'s game and everything it includes, so it needs nothing beside it. **File › New as › Atari 2600 (6502)** is smaller still: one frame of rolling colours.

**Help › How To Code › The Atari 2600** opens this guide.

## Build and run: F9

Press **F9**. Limoniter assembles the source, and if there's a problem, marks the line and stops there. Otherwise it makes a cartridge, and runs it. The first time, it asks where: the **built-in Atari 2600**, **Stella** or **MAME**, if they're installed. **Retro › Run on** changes it later.

Limoniter knows 2600 source by this line, near the top:

```asm
; machine: atari 2600
```

or, without it, by code that waits for `WSYNC` and fills a cartridge to its last byte. The cartridge must come out at exactly 2K, 4K, 8K, 12K, 16K or 32K, which the vectors at `$FFFC` see to: they're the last four bytes.

### The built-in 2600

It runs in a panel beside the source, with sound. Click its picture to play with the keyboard:

| | Left joystick | Right joystick |
|---|---|---|
| Up, down, left, right | the arrow keys | Y, H, G, J |
| Button | Space | F |

Enter is RESET and Backspace is SELECT, and the difficulty and TV switches are buttons under the picture. **Controls…** changes the keys. It takes 2K, 4K, F8, F6, F4 (with or without the Superchip), FA, E0, E7 and 3F cartridges ([chapter 13](13-bank-switching.md)). It has no paddles.

### Stella and MAME

**Stella** (<https://stella-emu.github.io/>) is the 2600's own emulator, and has been worked on since the 1990s. Its debugger shows the TIA's every register, and it knows every kind of cartridge and controller. Test in it before you release anything. Press backquote in it for the debugger.

**MAME** (<https://www.mamedev.org/>) has the 2600 as `a2600` (NTSC) and `a2600p` (PAL), and needs no ROM files for it. It was written separately from Stella, so it's a useful second opinion.

## The assembler

Limoniter's 6502 assembler takes the syntax of **DASM**, which most 2600 source is written for: `processor 6502`, `seg` and `seg.u`, `org` and `rorg`, `.byte` and `.word`, `ds`, `align`, `include`, `if` and `endif`. Three of those matter more here than on other machines:

- **`seg.u`** is room for variables: labels, and no bytes. It's how the 2600's RAM is given names.
- **`org` and `rorg`** put a bank at one place in the file and give it another address to run at ([chapter 13](13-bank-switching.md)).
- **`align 256`** moves on to the start of a page, for tables that timed code reads ([chapter 14](14-speed.md)).

**How many cycles** each instruction takes can be shown at the right of its line: turn on **Cycle counts beside 6502, Z80, 6809 and 68000 code** in Retro › Commodore 64 (it does for every machine). "4/5" is 4, or 5 if it crosses a page. Select some lines and the status bar adds them up. You'll look at that more than at anything else.

After a build, **the memory map** over the Output panel shows how much of the cartridge is used.

### From the command line

`limoniter --assemble SOURCE OUTPUT.a26` assembles as F9 does, without opening a window. `NAME=VALUE` after it sets a value the source gives with `NAME equ`, so one source makes a cartridge for each TV:

    limoniter --assemble ch15_game.asm duckrow-ntsc.a26 TV=0
    limoniter --assemble ch15_game.asm duckrow-pal.a26 TV=1

## Debugging

Click beside a line's number to put a **breakpoint** there, and press F9. When the program reaches it, it stops, the line is marked, and the registers are shown with **where the beam is**: its line, and the cycle in the line. The picture shows what's been drawn of this frame, as far as the beam has got.

That makes counting cycles easy to check. Put a breakpoint on the `STA` you think ends on cycle 28, and **Step**: the cycle is in front of you.

A **watchpoint** stops when a variable is written, and a breakpoint can have a condition. They work as on the built-in Spectrum.

A write to `$2D`, an address the TIA doesn't use, goes to the Output panel as text, a line at a time: `STA $2D` is the 2600's `print`. A real machine ignores it.

## Drawing

**Retro › Atari 2600 › Sprites and playfield** draws both, in the TV's colours and the shape the TV shows them (a pixel is about 1.7 times as wide as a line is tall). What it makes goes into your source as `.byte` lines, right way up or upside down, or out as a whole program that shows it. A playfield can be made from a picture.

**Retro › General › Sound effects** does the same for the TIA's sound, with a player to call once a frame.

## Reading other people's cartridges

**Retro › General › Disassemble…** takes a cartridge, works out how it switches its banks, and writes source that assembles back to the same bytes, with the registers named, the cycles counted, and any line that takes more than 76 cycles pointed out. There's no better way to see how a game you remember was done.

[‹ Introduction](01-introduction.md) · [Contents](README.md) · [The machine ›](03-the-machine.md)

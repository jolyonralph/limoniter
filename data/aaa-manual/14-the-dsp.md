# 14. The DSP3210

[‹ Discs and disks](13-discs-and-disks.md) · [Contents](README.md) · [Speed and timing ›](15-speed-and-timing.md)

The Amiga 5000 has an AT&T DSP3210 at 50 MHz. Commodore's last designs for a big Amiga had the same chip. It's a second processor, made for sound and pictures: it can do a multiplication and an addition of real numbers with every instruction, and there are 12.5 million of those a second.

The Amiga 1600 has none, so have another way of doing the job.

## Is it there?

```asm
	move.l	$DD005C,d0
	addq.l	#1,d0
	beq	.none			; all ones: nothing's there
```

`$DD0080` is a byte. 0 holds it in reset, and `$81` lets it go.

**Look for the AAA chips first** (chapter 2). On other machines something else may be at that address.

## How it starts

The DSP starts at the address that's in longword 0, and it sees the same memory as everybody. It also has 8K of its own, at `$5003E000`, where its program should be. What it fetches from there costs no one else anything, and comes at once.

So a program begins with a few instructions that copy the rest in and jump to it. [`examples/ch14_load.dsp`](examples/ch14_load.dsp) is those, and you can use it as it is.

## Talking to it

Two processors and a cache between them: that's what goes wrong.

- **Put the job in video RAM.** The emulated machines don't cache that. The 68040 keeps what you write to fast RAM in its cache, and the DSP reads what was there before.
- If something has to be in fast RAM, call `CacheClearU` after writing it, and before you say that it's there.
- **Write the flag last.** Everything else is then there when it's seen.
- One side only writes "asked", and the other only "done". Neither has to ask before writing.

[`examples/ch14_dsp.s`](examples/ch14_dsp.s) asks for a picture, shows it when it's done, and asks for the next. The DSP draws it straight into video RAM.

![Rings round two places, crossing](images/dsp.png)

It's 65,536 pixels, two squares and two sums to each, and it does about six of them a second. The 68040 has nearly all its time left.

## Its program

[`examples/ch14_rings.dsp`](examples/ch14_rings.dsp) is the source. The language looks like C and isn't. A line is one instruction, and one can do several things:

```
    *r5++ = a0 = a1 + *r1++ * *r2++
```

reads two numbers, multiplies them, adds `a1`, stores the answer in memory and in `a0`, and moves three pointers on. That's the instruction to build everything round.

### Late answers

It starts an instruction before the last ones are finished, and it doesn't wait for you.

| What you've made | Can be used |
|---|---|
| `a0`, in a sum | in the next instruction |
| `a0`, in a multiplication | three instructions later |
| Something stored by a real-number instruction | four later |
| A register loaded from memory | the next but one |
| A jump | is taken after the instruction that follows it |

The chip gives you the old value and says nothing. The assembler does: it underlines what's too soon, and says how much later would do. Put a `nop` in while you get it working, and then find something useful to do there. The example still has its `nop`s, so it could be faster.

Using the old value on purpose is a good trick. The Mandelbrot in the AAA Tests does it all through its inner loop. Put `.late` in front of such a part, and `.late off` after it, and nothing's said about it.

Three things are mistakes and not only warnings, as they were for AT&T's own assembler:

- using a register in the instruction after the one that loads it
- storing a register right after a real-number instruction whose first number comes from memory
- using a pointer, other than to store through again, right after a real-number instruction that stores through it and moves it on.

Limoniter's DSP does what you'd expect with all three, so a program from elsewhere may work here and not on the real chip.

### Numbers

Its real numbers aren't in the 68040's form, though they're 32 bits too. Pass whole numbers, and let the DSP turn them: `a0 = float32(*r1)`, and back with `int32`.

## Assembling it

Limoniter's 68000 assembler takes a DSP program in, and assembles it as it does:

```asm
Rings:	INCDSP	"ch14_rings.dsp"
```

- The program says where it will run, by `.org 0x5003F220` at its top, or the 68000's source does, by a number after the name: `INCDSP "rings.dsp",$5003F220`.
- With a label in front, the DSP's own labels can be used from the 68000's side. `round` in the DSP's source is `Rings_round`.
- A mistake in the DSP's source is shown in its own file.

Open a `.dsp` file and it's coloured, and checked as you type. The Output panel and the instruction reference know its instructions. F9 there finds the 68000 source in the same folder that takes it in, and runs that. Assemble and save writes the bytes alone, to a `.bin`.

Besides AT&T's language there are `.word`, `.half`, `.byte`, `.float` (in the chip's own form), `.space`, `.align`, `.org`, `.include`, `.incbin` and `.late`. `lo(x)` and `hi(x)` are the halves of an address.

It works the other way too: Tools, Disassemble has the DSP3210, and what it writes can be assembled again.

## Finding what's wrong

Set breakpoints beside the lines of the `.dsp` file and press F9 on the 68000 source that takes it in. The DSP stops before that instruction, and the rest of the machine with it. **Step the DSP**, or the Step key, does one instruction.

The panel's **Signal processor** shows what's hard to work out in your head:

- each accumulator as it is, and beside it what the multiplier would be given of it *now*, if that's still the older one
- the numbers on their way to memory, and how many instructions until they're there
- the flags as they are, and as a branch would see them now
- the loop it's in, and the DSP's own memory

The lines are found by address, so give `.org`, or `INCDSP`, the address that the code runs at, not the one it's copied from.

## What it's good at

| | 68030, 25 MHz | 68040, 33 MHz | DSP |
|---|---|---|---|
| The Mandelbrot set, 320x240, 64 rounds | 14.7 s | 3.2 s | 1.24 s |

That's from the AAA Tests, whose Mandelbrot can use any of them. An MP3 player is the other thing it's been used for here, and it plays CD-quality stereo as it decodes.

Leave it out for things with many decisions in them. And don't have it copy pictures: the blitter does that.

---

[‹ Discs and disks](13-discs-and-disks.md) · [Contents](README.md) · [Speed and timing ›](15-speed-and-timing.md)

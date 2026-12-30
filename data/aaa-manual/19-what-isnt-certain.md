# 19. What isn't certain

[‹ Index of calls](18-calls.md) · [Contents](README.md)

For anyone who's building one of these machines, in software or an FPGA, or who finds that a program doesn't work on somebody else's.

## Chosen by us

The document doesn't say, or says two things, and Limoniter had to do something.

| | What we chose |
|---|---|
| Telling AAA by `VPOSR` | bits 14 and 13 are 1 and 0, with bit 12 for NTSC as before |
| `MONICAID`'s upper byte | `$FC`, as AA's has for the widest memory. Only the lower is given |
| `ZDBPSEL`, the genlock's plane | three bits, as ECS had. The register's table gives four |
| The bus's speed for PAL | as much slower as the older machines' was. One rate is given, NTSC's |
| Setting up a blit | 4 cycles. No figure's given |
| A backwards blit's origins | the lower right pixel, inside the rectangle |
| A sort's order | the smallest first |
| A clipped line | what's outside takes no time |
| HAM8 with eight planes | what's changed is a gun's upper six bits, and the lower two stay as they were, as in AA |
| A joined pair of sprites' pens | the odd one's setting |
| `COPCON` | the danger bit's set by itself for the blitter's level only |
| `BEAMCON0` while it's locked | writes from programs that don't know of the lock do nothing |
| `ERSY` with no genlock | the beam's said to stand still, and the picture goes on |
| One sound beside the whole | half of the most the output can show |
| The DSP | its memory cycles don't slow the chips |

If you know better, from having worked on it or from a chip, we'd like to hear.

## Not emulated

- The disk controller's new formats: anything but raw MFM and the CD's sound
- Scrolling the overlay
- Grabbing a video's frames
- Reading the pots, and sampling sound by them
- Several of each chip (the 64-bit system), and blitters outside Andrea
- The registers marked *no* in [chapter 17](17-registers.md)
- Whatever Andrea does with the old blitter's words in pairs, which makes it faster than here

A program that uses one of those can't be tried here, and we don't know if our reading of it's right.

## Ours, and not Commodore's

- The machines, and their names: which processor, how much memory and where, the hard disk's port, the CD-ROM drive's
- The Amiga 5000's DSP, and its place, which is where the Amiga 3000+ had it
- Kickstart 3.3: the modes' numbers, the names and offsets of the new calls

They're written down in full in `kick33-spec/SPEC.md` in Limoniter's source, so that another ROM can be the same. A program that keeps to chapters 3 to 5 runs on either.

## If it works here and not elsewhere

In the order we'd look:

1. A register written while the blitter was busy. Limoniter forgives some of that.
2. `BLTFUNCX`'s upper byte. The size is in it twice, and Limoniter looks at one of them.
3. Bits that aren't used, and aren't 0.
4. Something that counts on how long another thing takes.
5. A longword register written by a word.

---

[‹ Index of calls](18-calls.md) · [Contents](README.md)

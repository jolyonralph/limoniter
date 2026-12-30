# 2. The machine

[‹ Introduction](01-introduction.md) · [Contents](README.md) · [A first program ›](03-a-first-program.md)

## The four chips

| Chip | What it does | On older machines |
|---|---|---|
| **Andrea** | The bus, the beam, the copper and the blitter | Agnus, Alice |
| **Linda** | Holds a whole line of the picture and unpacks its pixels | nothing |
| **Monica** | Colours, sprites and playfields | Denise, Lisa |
| **Mary** | Sound, disks, serial ports, interrupts, joysticks | Paula |

Linda explains most of what's different. An older Amiga fetches the picture as it shows it, all the way along each line. An AAA one fetches a line early, in one go, into Linda, and shows it from there. So the picture's fetch is out of the way quickly. But nothing that you change halfway along a line can change that line, except a colour.

## The two machines

| | AAA Amiga | Amiga 5000 |
|---|---|---|
| Processor | 68EC030, 25 MHz | 68040, 33 MHz |
| Video RAM | 4 MB | 4 MB |
| Fast RAM | 4 MB | 8 MB |
| DSP | none | DSP3210, 50 MHz |
| Floppy, CD | high density, double speed | the same |

The first is the cheaper machine Commodore had in mind. The second is ours: the most a high-end one might have been. An accelerator can be put in either, a 68060 too. So find out what you have, and don't count cycles.

A 68EC030 has no MMU and no FPU.

## Memory

| Address | What's there |
|---|---|
| `$00000000`–`$003FFFFF` | Video RAM. The chips can only see this. `MEMF_CHIP` |
| `$00BFD000`, `$00BFE001` | The two CIAs, as ever |
| `$00D80000`–`$00D800FF` | The hard disk's port |
| `$00D80100`–`$00D801FF` | The CD-ROM drive's port |
| `$00DD005C`, `$00DD0080` | The DSP's (Amiga 5000) |
| `$00DFF000`–`$00DFFFFF` | The chips' registers: `$1000` bytes of them now, not `$200` |
| `$00E00000`, `$00F80000` | The two halves of a megabyte of ROM |
| `$07C00000`–`$07FFFFFF` | Fast RAM on the AAA Amiga. With 8 MB, as the Amiga 5000 has, it begins at `$07800000`, and with 16 MB at `$07000000` |

Fast RAM ends in the same place on both. Never use these addresses: ask `AllocMem`, or give your sections their kinds.

```asm
	SECTION	code,CODE		; anywhere, which is fast RAM if there's any
	SECTION	pictures,BSS_C		; video RAM
```

Put only what the chips need in video RAM: pictures, samples, sprites and copper lists. Code and tables run faster out of fast RAM, and there they don't take the bus from the chips.

There's no Ranger memory and none at `$00C00000`, so a program that looks there and assumes finds nothing.

## Registers

Those below `$200` are the old ones, a word each, and they do what ECS's did. Those from `$200` on are new and are **longwords**. Write them with `move.l`. A byte or a word written to one puts nothing useful in the rest of it.

Many things have both. The sound channel, plane pointer or window you knew is still at its old address, and a wider one with the same name and an `X` after it is at a new address:

| Old | New | |
|---|---|---|
| `DMACON` `$096` | `DMACONX` `$290` | bit 31 sets or clears, where 15 did |
| `INTENA` `$09A` | `INTENAX` `$294` | the same |
| `INTREQ` `$09C` | `INTREQX` `$29C` | the same |
| `COP1LCH` `$080` | `COP1LCX` `$280` | a whole address at once |
| `BPL1PTH` `$0E0` | `BPL1PTX` `$3E0` | |
| `COLOR00` `$180` | `COLORNW` `$C00` | 24 bits, and 256 of them |

They're two ways to the same place, not two places. Using the old one usually puts away whatever only the new one can say. So an old program that writes only the old ones gets the old behaviour, which is the point of having both.

**Using both for one DMA channel is a mistake people make.** The disk, sprites, copper and sounds 0 to 3 have an enable bit in each register: the old bit is for fetches of words, the new for longwords. Setting one puts the other away. Choose one for each channel and stay with it.

## Is this an AAA machine?

```asm
	move.w	$DFF004,d0		; VPOSR
	and.w	#$6000,d0
	cmp.w	#$4000,d0
	beq	ItIs
```

Bits 14 and 13 are 1 and 0 on AAA and on nothing else. *(Chosen, from what the document says of that register.)*

A program that goes by the system doesn't need this. It asks whether a screen mode is there: see [chapter 5](05-programs-for-every-amiga.md).

Two others can be of use. `$DFF07C`, which says `$F8` in its lower byte for AA's Lisa, says `$F0` for Monica. And bit 4 of `POTINP` (`$DFF016`) is 1 for Mary, where Paula has 0.

---

[‹ Introduction](01-introduction.md) · [Contents](README.md) · [A first program ›](03-a-first-program.md)

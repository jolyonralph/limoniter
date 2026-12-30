# 17. Index of registers

[‹ Converting AA games and demos](16-converting-aa-games-and-demos.md) · [Contents](README.md) · [Index of calls ›](18-calls.md)

Offsets are from `$DFF000`. **R** is read, **W** written. Names with an X or an N at the end are new, and are longwords. In the last column: *no* is a register that Limoniter doesn't emulate.

## Below $200: as on ECS

These do what they did, so here they're only named. The ones to be careful with are marked.

| Offset | Name | |
|---|---|---|
| `$002` `$004` `$006` | `DMACONR` `VPOSR` `VHPOSR` | `VPOSR` bits 14, 13: 1, 0 on AAA |
| `$008`–`$00E` | `DSKDATR` `JOY0DAT` `JOY1DAT` `CLXDAT` | |
| `$010`–`$01E` | `ADKCONR` `POT0DAT` `POT1DAT` `POTINP` `SERDATR` `DSKBYTR` `INTENAR` `INTREQR` | `POTINP` bit 4: Mary |
| `$020`–`$036` | `DSKPTH`... `COPCON` `SERDAT` `SERPER` `POTGO` `JOYTEST` | |
| `$040`–`$074` | the old blitter | |
| `$07C` | `MONICAID` | lower byte `$F0` |
| `$07E` | `DSKSYNC` | |
| `$080`–`$08E` | `COP1LC` `COP2LC` `COPJMP1` `COPJMP2` `COPINS` `DIWSTRT` | |
| `$090`–`$09E` | `DIWSTOP` `DDFSTRT` `DDFSTOP` `DMACON` `CLXCON` `INTENA` `INTREQ` `ADKCON` | the fetch: [chapter 7](07-the-display.md) |
| `$0A0`–`$0DA` | sound, channels 0 to 3 | |
| `$0E0`–`$0FE` | `BPL1PT` to `BPL8PT` | |
| `$100` | `BPLCON0` | below |
| `$102` `$104` `$106` `$10C` | `BPLCON1` to `BPLCON4` | below |
| `$108` `$10A` | `BPL1MOD` `BPL2MOD` | |
| `$120`–`$17E` | sprites | |
| `$180`–`$1BE` | `COLOR00` to `COLOR31` | 12 bits, doubled to 24 |
| `$1C0`–`$1E4` | the monitor | |
| `$1DC` | `BEAMCON0` | below |
| `$1E4` | `DIWHIGH` | |
| `$1F0`–`$1F6` | `AUD4DAT` to `AUD7DAT` | new, but words |
| `$1FC` | nothing: AA's `FMODE` isn't here | |

### BPLCON0

| Bit | | Bit | |
|---|---|---|---|
| 15 | `HIRES` | 7 | HAM8 or HAM10 |
| 14–12 | planes, bits 2–0 | 5–4 | planes, bits 4–3 |
| 11 | HAM | 2 | interlaced |
| 10 | `DUAL` | 1 | `ERSY`: sync from outside |
| 9 | colour | 0 | `ENBPLCN3` |

### BPLCON2

| Bits | |
|---|---|
| 14–12 | the plane that's the genlock's |
| 11 | go by that plane |
| 10 | go by the colour table's bit 31 |
| 9 | no half-bright with six planes |
| 6 | playfield 2, or the overlay, in front |
| 5–3, 2–0 | how many pairs of sprites are in front of playfields 2 and 1 |

### BPLCON3 (with ENBPLCN3)

| Bits | |
|---|---|
| 15 | send lines more than once |
| 14–12 | the kind of pixel: 0 planes, 1 hybrid, 2 chunky, 3 PackLut, 4 Half 4, 5 Half 8, 6 Half 2, 7 PackHy |
| 11–9 | the pixel clock, MHz: 0 the bus's 14.3, 1 28.6, 2 36.0, 3 31.7, 4 64.0, 5 44.0, 6 50.0, 7 110 |
| 8–7 | lines sent 4 times less this |
| 6 | `BASEN`: use `BPLOFFN` and `BPLCON4`'s upper byte |
| 5 | black border |
| 4 | no video in the border |
| 2 | no video anywhere |

### BPLCON4

15–8 turn the pens over (with `BASEN`). 7–4 and 3–0 are the upper four bits of even and odd sprites' pens.

### BEAMCON0

| Bit | |
|---|---|
| 15 | the copper counts the monitor's lines, not the picture's |
| 10 | `BEAMLCK`: the monitor's registers can't be changed |
| 6, 5 | NTSC, PAL |
| 4 | `BEAMEN`: the beam's on |

While it's locked, a write with neither bit 10 nor bit 4 does nothing *(chosen)*.

## The new ones

### Control and interrupts

| Offset | Name | | |
|---|---|---|---|
| `$204` | `VHPOSRX` | R | the line, and the pixel |
| `$20C` | `DMACONRX` | R | |
| `$210` | `ADKCONRX` | R | |
| `$218` `$21C` | `INTREQRX` `INTENARX` | R | |
| `$22C` | `VHPOSWX` | W | |
| `$28C` | `ADKCONX` | W | bit 31 sets or clears |
| `$290` | `DMACONX` | W | bit 31 sets or clears |
| `$294` `$29C` | `INTENAX` `INTREQX` | W | bit 31 sets or clears |
| `$408` `$430` | `PRITEST` `PRISET` | R, W | `PROPRI` and `BLTPRI` by themselves |
| `$424` `$560` | `GENERALR` `GENERALW` | R, W | 32 bits of yours |
| `$428` | `VPPOSRN` | R | the monitor's line, not the picture's |

**DMACONX:**

| Bits | | Bits | |
|---|---|---|---|
| 24 | `COPPRI` | 9 | `DMAEN`: everything |
| 23–20 | sounds 7–4, by words | 8 | `BPLEN` |
| 19–16 | sounds 7–4, by longwords | 7 | `COPENX`, the 32-bit copper |
| 15 | `OVRLAYEN` | 6 | `BLTEN` |
| 14, 13 | read: blitter busy, and all it wrote was 0 | 5 | `SPRENX` |
| 12, 10 | `PROPRI`, `BLTPRI` | 4 | `DSKENX` |
| 11 | `BBRSTENX`: blitter's bursts | 3–0 | sounds 3–0, by longwords |

**INTENAX and INTREQX:** 0 to 13 as in `INTENA`, 14 all of them (`INTENAX`), and

| Bits | Level | |
|---|---|---|
| 15–18 | 4 | sounds 0–3 ran out |
| 21 | 5 | a line's picture didn't come in time |
| 22–25 | 4 | sounds 4–7 |
| 26–29 | 4 | sounds 4–7 ran out |
| 30 | 1 | serial port 2 can take another |

**ADKCONX:** 26 all sound to both sides. 25–24 sound divided by 2 to that power. 14–8 as `ADKCON`'s, but for 11, which is part of the CD mode. 7 is `FASTB`, high-density disks at full speed. 6–0 are other new ways of the disk controller, of which only the CD's sound is emulated.

### The copper

| Offset | Name | |
|---|---|---|
| `$280` `$284` | `COP1LCX` `COP2LCX` | |
| `$404` `$550` | `COINTRER` `COINTREW` | bit 0: the blitter's end starts it. 16: asked for |
| `$538` `$53C` | `COPJMP3` `COPJMP4` | |
| `$540` `$544` | `COP3LC` `COP4LC` | |
| `$548` | `COPBLITLC` | |
| `$54C` `$554` | `COPRET` `COPRETC` | |
| `$534` | `COPWAIT` | *no* |

### The blitter

| Offset | Name | |
|---|---|---|
| `$238` | `BLTPATRNR` | R: the line's pattern, as it's now turned |
| `$23C` | `BLTLLENX` | *no*. R: how much of a line is left |
| `$244` | `BLTPMSKX` | bits that may change |
| `$24C` `$250` `$258` | `BLTASRCPTX` `BLTBSRCPTX` `BLTDSRCPTX` | bit addresses |
| `$25C` `$260` `$264` | `BLTASRCWDX` `BLTBSRCWDX` `BLTDSRCWDX` | width << 16 |
| `$268` | `BLTSIZEX` | height << 16, width |
| `$26C` `$270` `$274` | `BLTAORGX` `BLTBORGX` `BLTDORGX` | across << 16, down |
| `$278` | `BLTFUNCX` | go: [chapter 9](09-the-blitter.md) |
| `$43C` `$440` | `BLTLCLPAX` `BLTLCLPBX` | across << 16, down |
| `$444` `$448` `$450` | `BLTLCOLORX` `BLTLPATRNX` `BLTLPMSKX` | |
| `$454` `$458` | `BLTLMAPPTX` `BLTLMAPWDX` | |
| `$45C` `$460` `$464` | `BLTLEND1X` `BLTLEND2X` `BLTLFUNCX` | |
| `$468` `$46C` `$470` | `BLTADATX` `BLTBDATX` `BLTCDATX` | |
| `$480` | `BLTTST` | *no* |

### The display and the monitor

| Offset | Name | |
|---|---|---|
| `$3C0` | `HTOTALX` | |
| `$3C4` `$3C8` | `DIWSTRTX` `DIWSTOPX` | line << 16, pixel |
| `$3CC` `$3D0` | `HBSTOPX` `HBSTRTX` | |
| `$3D4` | `HCENTERX` | *no* |
| `$3D8` `$3DC` | `HSSTOPX` `HSSTRTX` | |
| `$3E0`–`$3F4` | `BPL1PTX` to `BPL6PTX` | |
| `$5D8`–`$5FC` | `BPL7PT` to `BPL16PT` | |
| `$488` `$49C` | `MONITORID` `MONTEST` | *no* |
| `$490` `$504` | `BPLOFFR` `BPLOFFN` | added to pens: even sprites, odd sprites, even planes, odd planes, a byte each |
| `$530` | `BPLOVRDAT` | the DMA's |
| `$568`–`$584` | burst, equalising and serration, `CLCNTR` | *no* |
| `$588` | `MLSYNC` | *no* |
| `$800` | `COLORNR` | R: 256 longwords |
| `$C00` | `COLORNW` | W: 256 longwords, bit 31 the genlock's |

### Sprites

| Offset | Name | |
|---|---|---|
| `$320`–`$33C` | `SPR0PTX` to `SPR7PTX` | |
| `$340`–`$37C` | `SPR0DATAX` `SPR0DATBX`... | |
| `$380`–`$3BC` | `SPR0POSX` `SPR0CTLX`... | [chapter 10](10-sprites-and-the-overlay.md) |
| `$298` | `CLXCONX` | planes that count << 16, and what they must be |
| `$494` `$498` | `CLXCONOEN` `CLXCONODN` | the same for a chunky pixel |

### Sound, disk and serial

| Offset | Name | |
|---|---|---|
| `$2A0` + 24 × n | channels 0 to 3 | [chapter 11](11-sound.md) |
| `$4A0` + 24 × n | channels 4 to 7 | |
| `$208` `$214` | `DSKDATRX` `DSKBYTRX` | R |
| `$220` `$224` | `DSKPLLP` `DSKPLLF` | the data separator; only the CD's sound |
| `$234` `$27C` | `DSKPTX` `DSKSYNCX` | |
| `$594` `$598` `$5A0` | `DSKGAP` `DSKLENN` `DSKBKPT` | only the CD's sound |
| `$590` `$59C` `$5A4` | `DSKCRCI` `DSKHDPT` `DSKTST` | *no* |
| `$41C` `$484` `$48C` | `SERDATR2N` `SERDAT2N` `SERPERN` | the second serial port. It sends to nowhere |

### Memory

| Offset | Name | |
|---|---|---|
| `$400` `$47C` | `RAMATRN`, read and written | what RAM there is. The ROM's |

## The CD-ROM drive's

Longwords from `$D80100`.

| Offset | Read | Written |
|---|---|---|
| `$00` | `CDRM` | |
| `$04` | blocks on the disc | |
| `$08` | 0: a disc's in. 1, 2, 3: interrupts asked, for a change, the end of playing, the end of a read | 1 to 3 take them back |
| `$0C` | discs in and out since power-on | |
| `$10` `$14` `$18` | | first block, how many (1 to 32), address |
| `$1C` | 3 reading, 4 read, 0 moved, 1 couldn't, 2 no disc | 1 read data, 2 read sound, 3 move it to memory, 0 give up |
| `$20` | interrupts wanted: 0 a change, 1 the end of playing, 2 of a read | the same |
| `$24` | first track << 16, last | |
| `$28` | the chosen track's first block | the track, or `$AA` for the end |
| `$2C` | what it is: 1 data, 2 sound | |
| `$30` `$34` | | play from, and stop before |
| `$38` | 0 no, 1 playing, 2 paused, 3 finished, 4 couldn't | 0 stop, 1 play, 2 pause, 3 go on |
| `$3C` | the block being played | |
| `$40` | how loud, left << 16 and right, to `$8000` | the same |
| `$44` | 0: the digital sound goes to Mary | the same |

## The hard disk's

Longwords from `$D80000`: `$00` `AAAD`, `$04` blocks of 512 bytes, `$08` the first longword on it. Written: `$0C` first block, `$10` how many (to 128), `$14` address, `$18` 1 to read or 2 to write. `$18` is then 0 if it went well.

## The DSP's

`$DD0080`, a byte: 0 reset, `$81` run. `$DD005C`, a longword: all ones if there's none. [Chapter 14](14-the-dsp.md).

---

[‹ Converting AA games and demos](16-converting-aa-games-and-demos.md) · [Contents](README.md) · [Index of calls ›](18-calls.md)

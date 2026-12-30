# 13. Discs and disks

[‹ Genlock](12-genlock.md) · [Contents](README.md) · [The DSP3210 ›](14-the-dsp.md)

## The CD-ROM drive

Both machines have one, a double-speed drive: 150 blocks of data a second, which is 300K. It plays audio discs, and discs with both.

**It isn't Commodore's.** Their plans had SCSI. This is a small port of our own, so a program that goes by `cd.device` or by files will outlive one that goes to the port.

### Files

A disc of data is `CD0:`. Open files on it. With the system running there's no better way.

### cd.device

It takes the requests that the CD32's took, with the same numbers. [`examples/ch13_cdplay.s`](examples/ch13_cdplay.s) runs from a Shell, lists what's on a disc, and plays its first track of sound for ten seconds:

```
Track 1 begins at block 0: data
Track 2 begins at block 217: sound
Playing track 2.
```

What's on the disc is `CD_TOCLSN` (35). It fills in entries of six bytes. The first is about all of it, and the rest are a track each:

| Byte | The first | The others |
|---|---|---|
| 0 | the first track | bit 6: it's data |
| 1 | the last | its number |
| 2–5 | where the disc ends | where it begins |

Playing is `CD_PLAYTRACK` (37): the track in `io_Offset` and how many in `io_Length`. **It's answered when it's over.** So send it with `SendIO` and go on, and end it with `AbortIO` and `WaitIO`.

### On the hardware

Longwords from `$D80100`. Read `+0`, and if it isn't `CDRM` there's no drive. To play:

```asm
	lea	$D80100,a4
	move.l	#2,$28(a4)		; track 2
	move.l	$28(a4),$30(a4)		; play from its first block
	move.l	#$AA,$28(a4)		; the disc's end
	move.l	$28(a4),$34(a4)		; and stop there
	move.l	#1,$38(a4)
```

`+$3C` is then the block that's being played. **That's the clock to run a demo by.** There are 75 a second, and they can't drift from the music, because they are it.

To read: the block in `+$10`, how many in `+$14` (32 at most), 1 in `+$1C`. When `+$1C` stops saying 3, put the address in `+$18` and 3 in `+$1C`. The rest of the registers are in [the index](17-registers.md).

### Music and data together

The drive has one head. While it plays it can't read somewhere else, except that sound close to what's playing is there already. A demo that plays from the CD loads everything first.

A disc with a program on track 1 and music after it is a **mixed-mode** disc, a `.bin` with a `.cue`. Limoniter takes those, and both in one ZIP.

## Floppies

The drives are high density: 1.76 MB in Amiga format. **Mary reads and writes a high-density disk at its full speed**, 5 turns a second, twice what an A4000 can do: Paula couldn't take bits so fast, so Commodore's drive slowed the disk to half. An AAA drive still does that for a program that only knows Paula's way, so old code goes on working. Kickstart 3.3's trackdisk.device uses the full speed (from Limoniter 0.27.1), and puts Paula's back after each track. A trackdisk.device program sees 22 sectors to a track and not 11.

**If you go to the disk hardware**, ask the drive what it is first, and expect 22 sectors. Bits of `ADKCONX` choose the rates:

| Bit 7 | Bit 8 | |
|---|---|---|
| 0 | 1 | ordinary disks at full speed, and high-density ones at half: Paula's way |
| 1 | 0 | high-density disks at full speed: Mary's own |

Old loaders that read raw tracks work. Mary's other new ways of reading a disk aren't emulated, except the CD's sound.

## The hard disk

Its port is at `$D80000`, and it's the simplest that could be: a block's number, how many, an address and a command. Programs should go through AmigaDOS.

---

[‹ Genlock](12-genlock.md) · [Contents](README.md) · [The DSP3210 ›](14-the-dsp.md)

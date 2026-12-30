# 11. Sound

[‹ Sprites and the overlay](10-sprites-and-the-overlay.md) · [Contents](README.md) · [Genlock ›](12-genlock.md)

Mary has eight channels where Paula had four. Each can play samples of 8 or 16 bits, to either side or both, with volumes of 2,047 steps.

The first four are at Paula's old addresses too. Used there they are Paula's: 8 bits, 64 volumes, left, right, right, left. Old players play.

## A channel

Channels 0 to 3 begin at `AUD0LCX` (`$DFF2A0`), and 4 to 7 at `AUD4LCX` (`$DFF4A0`), 24 bytes to each:

| Offset | | |
|---|---|---|
| 0 | `LCX` | the address |
| 4 | `LENX` | its length, **in words**, whatever the samples are |
| 8 | `PERX` | the period, in the **upper half** |
| 12 | `VOLX` | the volume: 12 bits with a sign, at the **very top** |
| 16 | `DATX` | data, which the DMA writes |
| 20 | `CTL` | see below |

`CTL`:

| Bit | |
|---|---|
| 7 | turbo: the volume's lowest six bits are left out |
| 6 | stop at the end, and don't go round |
| 5 | the period's in 64ths |
| 4 | samples of 16 bits |
| 3, 2 | this channel changes the next one's period, or volume, and isn't heard |
| 1, 0 | to the left, to the right |

**A channel with neither 1 nor 0 can't be heard.** If it's silent, look there first.

## Volume

```asm
	move.w	Loud,d0			; -2047 to 2047
	ext.l	d0
	moveq	#20,d1
	lsl.l	d1,d0
	move.l	d0,aud_VOL(a0)
```

A volume less than 0 turns the wave over. Play the same sound on both sides with one turned over, and it seems to come from nowhere in particular.

Paula's 64 is 2047 here. So a player's volume is times 32, and 64 is a special case.

## Periods

A period is colour clocks to a sample: 3,546,894 a second on a PAL machine and 3,579,545 on an NTSC one.

```
period = clock / samples a second
```

With bit 5 it counts 64ths of one. High notes are then in tune, which Paula's weren't: the step between her two shortest periods is about a seventh of a semitone. The largest number is 65,535 all the same, so with bit 5 a sample can't last longer than 1,023 clocks: **3,464 a second is the slowest.**

There's no lowest period of 124 now. The DMA doesn't have one turn a line, but comes when it's wanted. 44,100 a second in 16 bits is period 80.4, so it's 5,147 with bit 5.

## Starting and stopping

In `DMACONX`:

| | Longwords | Words |
|---|---|---|
| Channels 0–3 | bits 0–3 | use `DMACON` for Paula's kind |
| Channels 4–7 | bits 16–19 | bits 20–23 |

Longwords take half as many turns on the bus. Use them, and begin your sample at a multiple of 4.

To change sample, write the new address and length while the old one plays: they're taken up when it goes round. To start again at once, turn the channel off and on. There's no wait needed between the two, as there was with Paula, for her channel had to finish a sample to notice.

Bit 6 of `CTL` is what Paula's coders wanted most. A sound plays once and stops, with no interrupt and no silent loop after it.

## An example

[`examples/ch11_sound.s`](examples/ch11_sound.s) plays a chord of four notes on all eight. Each note has a channel to the left and one to the right, and their volumes swell and fade against each other, so it wanders from side to side.

All eight play the same wave, at periods of their own:

```asm
; A3, E4, A4 and C sharp 5: 220, 329.63, 440 and 554.37 a second.
Notes:	dc.w	4031,2690,2015,1599
```

That's 3,546,894 × 64 / (220 × 256), and so on.

## All eight at once

One channel at full volume is half of the most a side can say *(chosen: the document isn't clear about it)*. So eight of them, four to a side, come to twice too much, and they're clipped. Bits 25 and 24 of `ADKCONX` divide the lot: 1 by two, 2 by four, 3 by eight. Bit 26 sends everything to both sides.

## Songs

LimTracker, Limoniter's tracker, writes songs for all eight channels: New as, Music, **AAA Amiga, 8 tracks**. Its Disk menu has a box for them, with each track's channel, sides and volume, and each sample's rate. **Export** there makes what a program needs:

| | |
|---|---|
| `song.lta` | the song. Any memory will do, and fast RAM is best |
| `song.smp` | its samples, for the chips' memory at a multiple of 4 |
| `replay.i` | the replayer, to include among your code |
| `song.s` | a program that plays it, with `aaa.i` and `start.i` that it includes |

Players usually work a song out as they go: periods, slides, envelopes, vibrato. This one's been worked out already. For each tick there's a list of what's to be written to the chips, and only what's different from the tick before. Lists that are the same are kept once.

```asm
	lea	Song,a0
	lea	Samples,a1
	bsr	LT_Init
	moveq	#0,d0			; from the start
	bsr	LT_Play
```

Then once a frame `bsr LT_Tick`, if the song's ticks are as long as your frames: 60 a second is a tempo of **150**, and 50 is one of 125. For any other tempo there's `LT_Frame`, or a timer's interrupt by `LT_TimerOn`. The top of `replay.i` has them all.

The lists are code: a MOVE for each register, with its value in it, and an RTS. `LT_Tick` jumps to the next one, and that's all.

On the 25 MHz 68030, in ten songs of up to eight tracks, a tick took a seventh to a quarter of a line of the 31 kHz screen on average. The worst tick of all took a line and a half, starting several notes at once. A PAL television's line is twice as long, so halve those for one. With the song turned down by `LT_Volume` it's a line and a half more *(measured on Limoniter's emulator)*.

**The copper can play it.** Choose that in the box, and the lists are the copper's own instead, ending by going back to `COP2LC`. The song has to be in the chips' memory then. `LT_Copper` only finds the list, and you put its address in your own copper list for it to call, as in [chapter 8](08-the-copper.md). It can't be turned down that way.

To keep a demo in time with its music, put **E8x** in the song where something's to happen. It isn't heard. `LT_Mark` is then x, and `LT_Marks` goes up by one.

## Interrupts

| | Ended | Ran out of data |
|---|---|---|
| Channels 0–3 | `INTREQX` bits 7–10 | 15–18 |
| Channels 4–7 | 22–25 | 26–29 |

The first comes when a sound starts, and then each time that a sample's last word begins. By then the channel has asked for what follows, so the address and length that you write are for the sample after that. It's as it was with Paula: you're always one ahead, and you have a whole sample's time to be it.

## A CD's sound

The CD-ROM drive plays a disc by itself, straight to the speakers, for nothing: [chapter 13](13-discs-and-disks.md). For music in a demo that's the simplest there is.

---

[‹ Sprites and the overlay](10-sprites-and-the-overlay.md) · [Contents](README.md) · [Genlock ›](12-genlock.md)

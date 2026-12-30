# 12. Genlock

[‹ Sound](11-sound.md) · [Contents](README.md) · [Discs and disks ›](13-discs-and-disks.md)

A genlock puts the Amiga's picture over a video. AAA can say which pixels let it through better than any Amiga before.

In Limoniter, switch the genlock on in the Amiga's panel, and give it an MP4 or another video. It plays round and round.

## What it needs

- **A television's timing.** The Amiga's beam has to follow the video's, so it's a PAL or NTSC screen. That's `TELEVISION equ 1` for `start.i`. A VGA mode can't be genlocked.
- Nothing else. The chips always say which pixels are holes, and a genlock listens if there's one.

## Which pixels

By default, the background: pen 0. That's what older Amigas had, and it's awkward, for there's black in most pictures. There are three better ways:

| | |
|---|---|
| **By pen** | `BPLCON2` bit 10 on, and then bit 31 of each colour in the table says whether it's a hole |
| **By plane** | `BPLCON2` bit 11 on, and bits 14 to 12 say which plane. Planes only |
| **By pixel** | in the 16-bit kind, the top bit of the pixel |

And in `BPLCON3`, bit 4 keeps the border solid and bit 2 turns the whole thing off.

By pen is the one to use. Every pen can be a hole, or not, and it's one bit to change. Fade a title in by turning its pens solid, one by one.

By pixel is for pictures of 16 bits. It's the one kind that can have any colour solid beside any colour not.

## An example

[`examples/ch12_genlock.s`](examples/ch12_genlock.s) is a title strip with a hole that goes to and fro in it.

![A blue strip with a disc in it, on purple](images/genlock.png)

There's no genlock in this picture, so you see the colours of what would be holes: purple and pink.

```asm
KEY	equ	1<<31

	move.l	#KEY|$602060,COLORNW(a5)	; pen 0: a hole
	move.l	#KEY|$A040A0,COLORNW+4(a5)	; and pen 1
	...
	CWORD	BPLCON2,#$0400			; by the table's bits
	CWORD	BPLCON3,#HALF8|$0010		; and the border's solid
```

**Give your holes a colour that you'd notice**, as here. It's how you see them with no genlock.

## What isn't emulated

There's no partly clear: a pixel is the video's or yours. That's the chips and not Limoniter. Grabbing the video's frames into memory isn't there, and neither is a delay that the document lets you set for the signal.

---

[‹ Sound](11-sound.md) · [Contents](README.md) · [Discs and disks ›](13-discs-and-disks.md)

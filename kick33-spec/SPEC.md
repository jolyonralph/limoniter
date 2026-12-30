# Kickstart 3.3: what it adds to 3.1

Version 6, 30 December 2026. By the Limoniter project, given away under CC0.

Two ROMs are called 3.3: Limoniter's extension, which goes beside a person's own 3.1, and LimStart 3.3, which is written
from nothing. A program must not be able to tell which it's running on. This says what 3.3 has that 3.1 hasn't, as a
program sees it, and nothing of how either ROM does it. What 3.1 itself does is in Commodore's published books and
autodocs, and isn't repeated here.

**The rule for both:** nothing here changes in a ROM first. The change is made here and in the test, the number on the
second line goes up, and then each ROM follows. If this and the test disagree, the test's expected answers are right
until this has been put right.

## The test

`test/K33Test` is a program that asks everything below by public calls and structures alone. It writes a line for each
answer to the first serial port (115,200 baud, 8N1) and to the file `K33Test.out` in the current directory. 3.3 passes if
its lines are those of `results/expected.txt`. Lines that begin with `~` are pictures of sloped lines and ellipses, whose
edges aren't laid down: a difference there is to be looked at and isn't a failure. `compare.py` says what differs. The
last line is `end=0`; without it the test stopped on the way. `K33Test.adf` starts it by itself. `make` in `test` builds it.

The expected answers are the same on a 68040 and a 68060. The test's colours are its own, so a ROM's default palette
doesn't matter.

## Versions

- exec.library's version and graphics.library's are 43, revision 1. A program finds the calls below by asking for
  graphics.library 43.
- On a machine without the AAA chips the modes aren't in the database, and graphics.library may still say 40 and have none
  of the calls below (Limoniter's does). A program that wants them asks for 43 and does without if it can't have it.

## The machine

- The AAA chips are there if bits 14 and 13 of VPOSR (`$DFF004`) are 1 and 0. This is only as Limoniter's model has it.
- Video RAM (chip memory) is `$000000-$3FFFFF`, and all of it is given to the system, attributes `MEMF_CHIP`. The
  processor's own ends at `$07FFFFFF`, attributes `MEMF_FAST`: 4 MB from `$07C00000`, 8 MB from `$07800000`, or
  16 MB from `$07000000`. The AAA Amiga usually has 4 and the Amiga 5000 has 8, but either can have any of them. There's no
  register that says which, so it has to be looked for, and all there is given to the system. Nothing answers where there's none: a read
  there gives all ones and there's no bus error.
- The registers, the blitter, the copper and timing are in a separate description of the hardware, not here.
- A one-megabyte ROM has its first half at `$E00000` and its second at `$F80000`; the machine starts from the second.
- `$F00000-$F7FFFF` is for a ROM on a card, or for Limoniter's extension if the Kickstart is a 3.1.
- A disk of the machine's own is at the port described under Disks, and its CD-ROM drive at the one under Discs.
- Its floppy drives are high-density ones. As Commodore's did, a drive with a high-density disk in turns it at half the
  speed, so its bits come no faster than an ordinary disk's, and shows it by its identity (`$AAAAAAAA`, read on the ready
  line with the motor off, a bit at each selection). A track then has 22 sectors, or 11 with an ordinary disk in.

## Processors

3.3 runs on a 68030 and is tuned for one. (The AAA Amiga has a 68EC030 at 25 MHz, the Amiga 5000 a 68040 at 33.) It also runs on the 68040, 68060 and their versions without an FPU.

- On a 68060, whatever the processor leaves to software works in every program: the integer instructions the 68060 lacks,
  and with an FPU the floating-point instructions and kinds of number it lacks. `AttnFlags` has bit 7 (`AFB_68060`) set as
  well as those for the 68010 to the 68040. FPU registers are kept for each task.
- Limoniter's 68060 card has a ROM that does this for Kickstarts that don't. It begins with the longword `$33333360` and
  has a module called `68060.library`. **LimStart 3.3 does the work itself and must not start that module.**
- A program that opens `68060.library` or `68040.library` finds one, so that programs that load a processor library from
  disk when there's none don't.

## Display modes

These come after 3.1's in `NextDisplayInfo`, in this order, and `ModeNotAvailable` says 0 for each.

| ID | Name | Size | Bytes to a pixel | Pixel, ns | Resolution, ticks |
|---|---|---|---|---|---|
| `$00AA9000` | AAA:640x480 256 Colours | 640x480 | 1 | 35 | 22x22 |
| `$00AB9000` | AAA:640x480 32K Colours | 640x480 | 2 | 35 | 22x22 |
| `$00AC9000` | AAA:800x560 256 Colours | 800x560 | 1 | 28 | 18x18 |
| `$00AD9000` | AAA:800x560 32K Colours | 800x560 | 2 | 28 | 18x18 |
| `$00AE9000` | AAA:1024x768 256 Colours | 1024x768 | 1 | 16 | 14x14 |
| `$00BA1000` | AAA:320x240 256 Colours | 320x240 | 1 | 35 | 44x44 |
| `$00BB1000` | AAA:320x240 32K Colours | 320x240 | 2 | 35 | 44x44 |

- DisplayInfo: `PropertyFlags` `$80004340`; one sprite resolution, equal to the pixel's; 8 bits each of red, green and
  blue; `PaletteRange` `$FFFF`; `NumStdSprites` 1.
- DimensionInfo: `MaxDepth` 8; the smallest raster 16x16 and the largest 2048x2048; nominal, overscan and text rectangles
  all 0,0 to the size less one.
- `MaxDepth` is 15 for the 32K modes when it's the ScreenMode preferences that ask, so that people can choose them as
  true colour. Every other program is told 8. Programs of 3.1's time refuse a mode that says 15.
- MonitorInfo: a MonitorSpec called `aaa.monitor`, one for each monitor, which is also in the system's list of them. The
  test has its numbers.
- `GetDisplayInfoData` gives no more than it's asked for, and says how much that was.
- `CoerceMode` gives the viewport's own mode if its lines are sent as often as the other monitor's (640x480, 800x560 and
  1024x768 count as alike, and 320x240 with itself), and -1 if not. Screens that are alike can be seen at once, one pulled
  down in front of another, up to eight. A chunky screen and a television's can't.
- All screens can be dragged up and down, and one larger than its display can be scrolled both ways.

## Bitmaps

A **chunky** bitmap holds a byte or a word for each pixel, from left to right and then down. A byte is a pen. A word is
`0RRRRRGG GGGBBBBB`. There are two ways to get one:

- open a screen in one of the modes, of up to 8 planes, or 15 in the 32K modes;
- `AllocBitMap` with a chunky bitmap as its friend. It's of the friend's kind, unless it's one plane deep: that's a mask,
  and a plane of bits as ever.

For either:

- `GetBitMapAttr` gives the width in pixels, the height, and a depth of no more than 8. It never says `BMF_STANDARD`.
- In the structure `BytesPerRow` is the row's real length in bytes, a multiple of 16 pixels. `Rows` is the height. `Depth`
  is at most 8. All eight plane pointers are the first pixel's address. `pad` is `$AAA1` for bytes and `$AAA2`
  for words. A program should use `LockChunky` and not these.
- There are 256 pens in every mode. On a 32K screen a pen is drawn as the colour it has when it's drawn: changing the pen
  later leaves what was drawn. `ReadPixel` and its relatives give the pen nearest the pixel's colour.
- A ColorMap for a 32K screen has 256 entries, even when 15 planes were asked for.
- `BMF_CLEAR` clears one, and the rest of 3.1's `AllocBitMap` flags mean what they did.

## Drawing

Every drawing call of 3.1's works on them, through layers or not, and leaves the same pens a planar screen of 8 planes
would have. The test covers RectFill, patterns, templates, lines, ellipses, scrolling, BltBitMap with every logic function
that's used, the arrays of pens, and the mask. And these, which the test doesn't: Text, AreaEnd, BltMaskBitMapRastPort,
ClipBlit, DrawImage, BltBitMapRastPort, BitMapScale, double buffers, hardware sprites and the pointer.

- The RastPort's mask works on bytes. On words it's all or nothing: the mask is ignored.
- On words, a logic function works on the bits of the colours and not on the pens, and COMPLEMENT turns over all 15.
- `Flood` works on bytes. On words it may do nothing (Limoniter's doesn't do it yet).

## New calls

Offsets are from GfxBase, in A6. Registers that aren't answers are kept as the autodocs' conventions have it (D0, D1, A0
and A1 are lost). Rectangles include their last row and column, and are cut to the RastPort's layer as other drawing is.

| Offset | Call | Registers |
|---|---|---|
| -1080 | `ReadChunkyPixels(rp, xstart, ystart, xstop, ystop, array, bytesPerRow)` | A0, D0-D3, A2, D4 |
| -1086 | `WriteRGBPixels(rp, xstart, ystart, xstop, ystop, array, bytesPerRow, format)` | A0, D0-D3, A2, D4, D5 |
| -1092 | `ReadRGBPixels(rp, xstart, ystart, xstop, ystop, array, bytesPerRow, format)` | A0, D0-D3, A2, D4, D5 |
| -1098 | `FillRGB(rp, xstart, ystart, xstop, ystop, colour)` | A0, D0-D3, D4 |
| -1104 | `LockChunky(bitmap, info)` | A0, A1 |
| -1110 | `UnlockChunky(bitmap)` | A0 |

- **ReadChunkyPixels** is `WriteChunkyPixels` the other way: a byte for each pen. It works on bitmaps of planes too. Its
  answer isn't 0 if it could.
- **WriteRGBPixels, ReadRGBPixels**: `format` 0 is three bytes, red, green, blue; 1 is four bytes, nothing, red, green,
  blue; 2 is the word above. They answer how many pixels there were, or 0 for another format or a bitmap that isn't chunky.
  Colours go to 15 bits by dropping the lowest three of each eight, and come back with the top three of the five repeated
  below them. On a bitmap of bytes, writing gives the nearest pen and reading gives the pen's colour.
- **FillRGB**: `colour` is `$00RRGGBB`. It answers 1, or 0 if the bitmap isn't chunky.
- **LockChunky** gives a program the pixels to write by itself. `info` is five longwords, filled in: the first pixel's
  address, bytes from row to row, the width, the height, and bytes to a pixel. It answers the first pixel's address, or 0
  if the bitmap isn't chunky, and then `info` isn't to be used. The caller has the blitter to itself, as after `OwnBlitter`,
  and must call **UnlockChunky** soon, and draw nothing by the system's calls till then.

## Disks

- The machine's hard disk is at the longwords from `$D80000`: +0 reads `AAAD` if there's one, +4 how many blocks of 512
  bytes, +8 the first longword on it (its file system). Written: +$C the first block, +$10 how many (128 at most), +$14
  the address, +$18 1 to read or 2 to write, done before the processor goes on. +$18 then reads 0 if all went well. It's
  one partition with no partition table, called `DH0`, and is started from before the ROM's.
- With no disk to start from, 3.3 starts the Workbench in the ROM, if one's there. How it's kept is each ROM's own affair.
- A floppy that can be started from comes first.

### Floppies on the AAA machines

DF0: is a high-density drive, and so is any other. With a high-density disk in it a drive says `$AAAAAAAA` when it's asked
what it is, as Commodore's did. With an ordinary one, or none, it says `$FFFFFFFF`, but DF0:, which every machine has, says 0.

How fast bits come is two bits of the longword ADKCONX (written at `$DFF28C`, read at `$DFF210`; bit 31 sets or clears the
others that are 1): FASTA is bit 8, the same bit as ADKCON's FAST, and FASTB is bit 7. A reset clears both.

| FASTB | FASTA | A bit takes | An ordinary disk | A high-density one |
|---|---|---|---|---|
| 0 | 1 | 2 microseconds | at its speed, 5 turns a second | at half speed, 2.5 turns a second |
| 1 | 0 | 1 microsecond | can't be read or written | at full speed, 5 turns a second |

A drive turns a high-density disk at half speed unless FASTB is set, so what was written for Commodore's own such drive works
as it did there. Writing ADKCON by its old address doesn't change FASTB. Whether a ROM uses the faster way is its own affair;
one that does puts both bits back afterwards, for programs that go to the hardware themselves.

A disk can be a PC's, of 720K (9 sectors to a track) or 1.44 MB (18), whose drive says the same of itself as an Amiga's.
The tracks are a PC's, MFM with a mark of three `$4489` before each heading and each sector, so 3.1's CrossDOS reads them as
`PC0:`.

A disk may be written to or be protected, which the drive says in its usual way (CIA-A's port A, bit 3). Limoniter protects
every disk it didn't make itself; `amirun` protects one unless it's given `--save`.

## Discs

The hardware, which every AAA machine has. Longwords from `$D80100`:

| | Read | Written |
|---|---|---|
| +0 | `CDRM` | |
| +4 | blocks on the disc, 0 with none | |
| +8 | bit 0: there's a disc; bit 1: it's asking for an interrupt for a change of disc; bit 2: for the end of playing; bit 3: for the end of a read | bits 1 to 3 set take them back |
| +$C | how often a disc has gone in or out since power-on | |
| +$10 | | the first block |
| +$14 | | how many, 1 to 32 |
| +$18 | | the address, a multiple of 4, in chip or fast memory |
| +$1C | 3 it's reading, 4 it's read, 0 it's been moved, 1 it couldn't be, 2 no disc | 1 to read data, 2048 bytes a block, or 2 to read sound, 2352; 3 to move what's been read to the address, done before the processor goes on; 0 to give up |
| +$20 | bit 0: a disc going in or out asks for an interrupt; bit 1: the end of playing does; bit 2: the end of a read does | the same |
| +$24 | the first track in the upper half and the last in the lower, 0 with no disc | |
| +$28 | the first block of the track chosen | a track to choose, or `$AA` for the disc's end |
| +$2C | what the track chosen is: 0 none, 1 data, 2 sound | |
| +$30 | | the first block to play |
| +$34 | | the block to stop before |
| +$38 | 0 not playing, 1 playing, 2 paused, 3 played to the end, 4 it couldn't | 0 stop, 1 play, 2 pause, 3 go on |
| +$3C | the block being played | |
| +$40 | how loud, left in the upper half and right in the lower, up to `$8000` | the same |
| +$44 | bit 0: the digital output is on Mary's disk input, and the floppy drives aren't | the same |

The interrupts are the ports' (level 2, INT2), shared with whatever else asks there. A reset stops the playing, gives up
any read, clears +$20, +$44 and the interrupts, and sets +$40 to `$80008000`. The rest, to `$D801FF`, reads 0 and is kept. The memory is written behind
the processor's caches.

It's a double-speed drive: 150 blocks a second of either kind, into memory of its own. A read ends when +$1C says anything
but 3, and that's when the interrupt comes, with 4, 1 or 2. A second one can't be asked for until then. After a read it goes
on by itself with the blocks after it, 32 at most, so that a read that begins with the next is that much sooner. Sound from
within 8 blocks of the one that's being played is there at once. (Until version 5, +$1C did the whole read before the
processor went on.)

The drive plays sound by itself, beside the machine's own, 75 blocks a second. Sound that's read is samples of 16 bits,
signed, left and then right, the high byte first, 588 pairs to a block; it can be read while the disc plays, and so shown as
it's heard. Between two tracks there can be blocks that are in neither, which are silent. Playing that comes to data stops
with 4, and so does a disc taken out, which then leaves +$38 at 0.

The digital output is for programs that want the sound as it's played, by way of the disk controller's CD mode. It sends
44,100 pairs a second whenever +$44 is set, silent ones when nothing's playing, and takes no notice of +$40. 3.3 doesn't use
it, and reads no floppy while it's on: a program that sets it has the disk hardware to itself first, and clears it after.

What 3.3 has for it:

- `cd.device`, unit 0, whose requests are `IOStdReq`s with the numbers trackdisk.device and Commodore's CD32 gave them:
  read (2), stop, start and the like do nothing, change number (13), change state (14; 0 in `io_Actual` with a disc in),
  protection (15, always protected), add and remove a change interrupt (20, 21) and geometry (22: 2048-byte sectors, type
  5, removable). Offsets and lengths are multiples of 2048, or it's `IOERR_BADLENGTH`; the address is a multiple of 4, or
  it's `IOERR_BADADDRESS`. Writing and formatting are error 28, no disc 29. Anything else is `IOERR_NOCMD`.
- And for sound, with the numbers, structures and meanings of Commodore's `devices/cd.h` and its autodocs: `CD_INFO` (32),
  `CD_CONFIG` (33, which changes nothing), `CD_TOCMSF` and `CD_TOCLSN` (34, 35), `CD_PLAYTRACK`, `CD_PLAYMSF` and
  `CD_PLAYLSN` (37 to 39), `CD_PAUSE` (40), `CD_QCODEMSF` and `CD_QCODELSN` (42, 43) and `CD_ATTENUATE` (44, at once,
  whatever time it's given). A play is answered when it's over; `AbortIO` ends one, as does another play, with -2.
  A `CD_QCODE` when nothing's playing or paused is error 37, and a play that comes to data 36. `CD_READXL`, `CD_SEARCH`,
  and the frame interrupts aren't there.
- One of its own, 64: reads sound. `io_Offset` is the first block, `io_Length` a multiple of 2352, and `io_Data` a multiple
  of 4.
- `CD0:`, what's on the disc, read only: ISO 9660, by the names of Rock Ridge if it has them, or else Joliet's, or else the
  plain ones without their version numbers. Upper and lower case are the same. Its volume is on the Workbench while the disc
  is in. A lock or a file on a disc that's taken out answers `ERROR_DEVICE_NOT_MOUNTED` until that disc is back.
  Rock Ridge's `AS` fields are a file's protection bits and comment. No disc is `ERROR_NO_DISK`, one that's something else
  `ERROR_NOT_A_DOS_DISK`, and all that would change it `ERROR_DISK_WRITE_PROTECTED`. A disc whose first track is sound is
  the same to it as no disc.
- A **CD player** for a disc whose first track is sound. It opens by itself, on a screen of its own, and begins to play: when
  such a disc goes in while the Workbench is there, when the Workbench opens with one in, and when the machine's started
  with one in and no floppy, CD or hard disk to start from. In the last case, 3.3 goes on to what it would have started when
  the player's closed. It plays by `cd.device`, shows the music as it's heard, and gives way to other screens as any does,
  still playing. The space bar plays and pauses, the arrows left and right change track, up and down change how loud it is,
  and Esc closes it and stops the disc; there are buttons for the same. How it looks is each ROM's own affair.
- 3.3 starts from a CD as from a floppy. A floppy that can be started from comes first, then a CD, then the hard disk.
  - If the disc's first 1024 bytes are a boot block with the right checksum, it's run as a floppy's is, with an open
    cd.device request in A1. If they aren't, a disc with `S/Startup-Sequence` is started from all the same.
  - `CD0:`'s volume is then `SYS:`, and `C:`, `S:`, `LIBS:`, `DEVS:`, `FONTS:` and `L:` lead to it. `ENV:` and `T:` are left
    to the disc's own `Startup-Sequence`, as on any disk: Workbench 3.1's makes them in `RAM:`.
  - The disc has to be in when the machine's turned on or reset.
  - No special files or markers are needed: no trademark file, and nothing in the disc's header.
  - Any other disc doesn't hold up starting. Discs for the CD32 and CDTV aren't promised.

## Real programs

After the test, these are run on both by hand: Workbench in each mode with a screen dragged; the ScreenMode preferences; a
paint program written for AGA; OS Bench and the AAA Tests from Limoniter's sources; AAADoom.

## Left open

- The exact pixels of sloped lines and ellipses (`~`).
- Whether 15 planes is said to more programs than the preferences.
- Sound of eight channels, the frame grabber and screens of more than 15 bits have no calls yet.

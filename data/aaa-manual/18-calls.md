# 18. Index of calls

[‹ Index of registers](17-registers.md) · [Contents](README.md) · [What isn't certain ›](19-what-isnt-certain.md)

What Kickstart 3.3 adds to 3.1. All are in graphics.library, version 43, whose base goes in `A6`. `D0`, `D1`, `A0` and `A1` aren't kept, as always. Rectangles include their last row and column.

| Offset | Call | Registers |
|---|---|---|
| −1080 | `ReadChunkyPixels(rp, x1, y1, x2, y2, array, rowBytes)` | A0, D0–D3, A2, D4 |
| −1086 | `WriteRGBPixels(rp, x1, y1, x2, y2, array, rowBytes, format)` | A0, D0–D3, A2, D4, D5 |
| −1092 | `ReadRGBPixels(rp, x1, y1, x2, y2, array, rowBytes, format)` | A0, D0–D3, A2, D4, D5 |
| −1098 | `FillRGB(rp, x1, y1, x2, y2, colour)` | A0, D0–D3, D4 |
| −1104 | `LockChunky(bitmap, info)` | A0, A1 |
| −1110 | `UnlockChunky(bitmap)` | A0 |

**ReadChunkyPixels** gives a byte for each pixel, its pen. It works on planes too.

**WriteRGBPixels** and **ReadRGBPixels** answer how many pixels there were, or 0 for a bitmap that isn't chunky. The formats:

| | |
|---|---|
| 0 | three bytes: red, green, blue |
| 1 | four: nothing, red, green, blue |
| 2 | a word: `0RRRRRGGGGGBBBBB` |

On a screen of pens, writing finds the nearest and reading gives the pen's colour.

**FillRGB**'s colour is `$00RRGGBB`.

**LockChunky** answers the first pixel's address, or 0, and fills in five longwords:

| Offset | |
|---|---|
| 0 | the first pixel's address |
| 4 | bytes from row to row |
| 8 | width |
| 12 | height |
| 16 | bytes to a pixel, 1 or 2 |

## Calls of 3.1's that matter here

| Library | Offset | Call |
|---|---|---|
| graphics | −1056 | `WriteChunkyPixels`: as `ReadChunkyPixels`, the other way |
| graphics | −798 | `ModeNotAvailable(id)`: D0 |
| graphics | −918 | `AllocBitMap(width, height, depth, flags, friend)`: D0–D3, A0 |
| graphics | −960 | `GetBitMapAttr(bitmap, what)`: A0, D1 |
| graphics | −882 | `LoadRGB32(viewport, table)`: A0, A1 |
| graphics | −888 | `SetChipRev(which)`: D0 |
| graphics | −270 | `WaitTOF()` |
| graphics | −456, −462 | `OwnBlitter()`, `DisownBlitter()` |
| intuition | −612 | `OpenScreenTagList(new, tags)`: A0, A1 |

## The modes

| ID | |
|---|---|
| `$00AA9000`, `$00AB9000` | 640x480 in 256 colours, and 32,768 |
| `$00AC9000`, `$00AD9000` | 800x560 |
| `$00AE9000` | 1024x768 in 256 |
| `$00BA1000`, `$00BB1000` | 320x240 |

## cd.device

Unit 0. An ordinary `IOStdReq`.

| Number | | |
|---|---|---|
| 2 | read | bytes, in whole blocks of 2048 |
| 13, 14 | change count, and whether there's a disc (0: yes) | |
| 20, 21 | tell me of changes, and stop | |
| 32, 33 | `CD_INFO`, `CD_CONFIG` | |
| 34, 35 | `CD_TOCMSF`, `CD_TOCLSN` | what's on it |
| 37, 38, 39 | `CD_PLAYTRACK`, `CD_PLAYMSF`, `CD_PLAYLSN` | answered when it's over |
| 40 | `CD_PAUSE` | |
| 42, 43 | `CD_QCODEMSF`, `CD_QCODELSN` | where it's playing |
| 44 | `CD_ATTENUATE` | how loud |
| 64 | ours: read sound, 2352 bytes a block | |

`CD_READXL`, `CD_SEARCH` and the frame interrupts aren't there.

---

[‹ Index of registers](17-registers.md) · [Contents](README.md) · [What isn't certain ›](19-what-isnt-certain.md)

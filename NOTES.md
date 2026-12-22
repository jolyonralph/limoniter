# repair25: Repair a copy of a damaged Amiga ADF

`src/media/write/amiga_repair.rs` (a child of `write` so it can use the `Adf` writer's block helpers, made `pub(super)`):
`repair(bytes, gaps) -> Repair`, `plan(path)`, `save(path)`, `repaired_names`. UI: `image_browser.rs` (button in the
disk view, `repair_open_image`), `greaseweazle_host.rs` (button under the summary after a read is named).
Tested: unit tests on built OFS/FFS DD/HD disks (data block, gap, mid-chain header, lost folder, root, bitmap, boot,
undamaged, deleted file not revived, DOS4 cache dropped), 400 random corruptions and truncations, an app-level test
that the button appears and the copy takes the replacement file, the gw read test. xdftool test is ignored (run with
`--ignored`). Not tested: real disks, DOS6/7 long-name disks (layout read from amitools), hard-link rebuilds,
disks whose root is so damaged AmigaFs can't open them (the browser button needs the image to open).
Decisions: a deleted file's header is never revived when the old bitmap is readable; when the root is lost and no
bitmap can be found, headers of long-deleted files with the root as parent can come back (the report names them).

# winword25: Word for Windows 1.x and 2.x documents

Built `src/legacy_docs/word_win.rs` (Kind::WordWin, "Word for Windows 1 and 2"), listed with the other old-document
readers (probe, ALL_KINDS, convert). High confidence for nFib 44/45, Medium for 33/35 (no real Word 1.x file seen).

Layout found, partly from the descriptions and partly from the one real Word 2.0 file (nFib 45):
- FIB: fcMin 0x18, fcMac 0x1C, ccpText/ccpFtn/ccpHdd 0x34/0x38/0x3C; (fc long, cb word) pairs: STSH 0x5E, plcffndRef
  0x64, plcffndTxt 0x6A (not used), bteChpx 0xA0, btePapx 0xA6, CLX 0x11E.
- CLX: 0x02, **2-byte** lcb, PLCF of pieces; each piece 8 bytes (flags 2, fc 4 file offset, prm 2); text is one byte
  per character, no compression bit. Only pieces give the text; FKP runs are in file offsets (fc), not CPs.
- bte PLCF: n+1 fcs and n 2-byte page numbers. FKP: 512 bytes, fcs, 1-byte word offsets, crun in byte 511.
  Character record: length in bytes, then a CHP prefix (bit 0 bold, 1 italic, 2 strike, 7 hidden of byte 0; byte 1
  bit 1 looked like "special" on picture marks). Paragraph record: length in WORDS, istd, 6-byte PHE, sprms (5 jc,
  24 in table, 25 row end), padded. Cells end with 0x07; the row-end paragraph is a lone 0x07 with sprm 25.
- Not decoded: underline (the real file had none; the CHP layout past byte 1 isn't confirmed), fonts, sizes, STSH names
  (headings assume styles 1 to 9 are heading 1 to 9), header/footer split, annotations, picture data (fcPic).

Tested: unit tests build a plain file and a fast-saved file whose two pieces are stored in reverse order with a
paragraph and a character run straddling them, a table, centring, heading, footnotes, fields, pictures; truncations
at every length and 1200 random corruptions never panic. The real file (ignored test, LIMONITER_WINWORD_SAMPLE) is read
whole. Not tested: any Word 1.x file, files with sections/footnote tables of real size, pictures.

## What Word 6 / 95 / 97 to 2003 would need
They start D0 CF 11 E0: OLE2 compound files. Needs (1) a compound-file reader (header, FAT/miniFAT chains, directory)
to pull out the "WordDocument" stream and "0Table"/"1Table" (97+); (2) a FIB with the 0x20-offset layout of Word 6
(nFib 101 to 104) or the variable FibRgW/FibRgLw/FibRgFcLcb of Word 97 (nFib 193+), with fWhichTblStm, fEncrypted
(RC4/XOR) and fComplex; (3) the CLX with 4-byte lcb, PCD entries whose fc has the fCompressed bit (compressed pieces are
1252 bytes at fc/2) and Prc modifiers; (4) FKP pages with 13-byte BX entries for paragraphs (Word 6/95: 1 byte offset plus
PHE) and 97's PAPX with cb in words; (5) the sprm tables, which are 1 byte in Word 6/95 and 2 bytes (with size classes
in the top 3 bits) in 97+; (6) the STSH with style names and the sprm-based style definitions for headings; (7) fields,
bookmarks, tables with sprmTDefTable, lists (PlfLst) and Unicode pieces; the fast-saved piece logic here carries over.

# bootblk25: Amiga boot block recognition

Modules: `src/amiga_bootblock_id.rs` (identify, brainfiles, the Settings choice), `amiga_bootblock_scan.rs` (folder
scan), `amiga_bootblock_get.rs` (download from Aminet, take the brainfile out of the LHA), `amiga_bootblock_host.rs`
(Scan box and Get box). `Volume::boot_block()` (AmigaFs) feeds the disk browser line; File properties has a "Boot block
is" row; Greaseweazle's `Guess.boot` is read from sectors 0 and 1 of the first track.

For the repair preview: `crate::amiga_bootblock_id::suggests_new_boot_block(&Identity) -> Option<bool>` (Some(true)
virus or damaged, Some(false) known harmless, None unknown), `identify(&[u8])`, `standard_boot_block(dos_type, root, new_style)`.

Formats read: (1) Safe Hex International's `Bootblock.brainfile` ("BBBF", v1.09, 207 entries, 4346 bytes). Worked out
from `Programmers/BootblockLibrary.doc`, the BBBF.h header and the library's own 68000 code: `BBBF`, u32 file total
(Limoniter doesn't check it: the library computes it with a multiply loop), u16 entry count, then entries of four
longword numbers (0 to 255), u32 total, name and NUL; a `$VER:` string last. A boot block matches an entry when the
four longwords of the 1024 bytes, added, equal the total. The library only checks blocks whose first three bytes are
"DOS"; names ending " anti" are anti-virus boot blocks (shown as Utility); every other hit is a virus. (2) Limoniter's
own text list: `hash16hex kind name` per line, hash = FNV-1a 64 of bytes 12..1024 (`code_hash`), kinds virus, loader,
intro or demo, utility, standard. Nothing writes it yet; it lets a person or script add loaders and intros.
Not read: VirusZ III's `VirusZ_III.Bootblocks` ("VZIIBOOT", the Virus Help Team's 1981 harmless boot blocks): its
format isn't documented anywhere found and its record layout and checksum could not be worked out in the time.

Licences. BBBF package (Aminet util/virus/BBBF109u.lha, Johan Eliasson, (c) Safe Hex International 1992 to 1994):
"freely distributable as long as all of its files are included in their original form without additions, deletions
or modifications", programs that use the library or brainfile may distribute them along, credit to SHI required, no
commercial program without SHI's permission, at most 6 dollars for distribution. So the brainfile is NOT bundled and
no part of it is in the tree or the tests: the person downloads it (Get it...), or chooses their own copy. The SHI
note warns to take the brainfile only from a trusted source. The download is pinned by size (18857) and SHA-1.
Virus Help Team's VirusZ_III.Bootblocks: its doc says "free for anyone to use"; not used, since unreadable.
The standard boot code is a few dozen bytes of system code given as data for recognition, as every virus checker did.

Tested: standard blocks in all DOS types, checksum, empty, non-DOS, hand-built BBBF and text brainfiles, 3000 rounds of
fuzzed brainfiles and boot blocks (never panic), the chosen brainfile, the LHA take-out with wrong size/hash/members,
the folder scan on temp ADFs (viruses first, Cancel), the Scan box and Get box in the app, a virus line in the disk
view, Identify. Not tested: any real virus or real brainfile in a test (none is in the tree); I did run the real
BBBF109u brainfile through the parser by hand (207 entries read, version 1.09). The header total isn't verified.
Decisions: Get it downloads from Aminet because the Virus Help Team site doesn't host the brainfile; DMS/ADZ disks are
scanned, but only plain ADFs open in the disk browser as AmigaDOS volumes with the line (ADZ and DMS unpack to ADFs
there too, so they get it as well). A boot block with a wrong checksum that a brainfile names is still called a virus.

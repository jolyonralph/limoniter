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

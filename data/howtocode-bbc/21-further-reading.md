# 21. Further reading

[‹ Releasing](20-releasing.md) · [Contents](README.md)

Everything this guide says rests on the documents below, and they say much more. Every link was fetched when the guide was written.

## The books

- ***The Advanced User Guide for the BBC Microcomputer***, by Andrew Bray, Adrian Dickens and Mark Holmes (1983). The one to have. Every call, vector, event and service call, and the hardware chip by chip: <https://stardot.org.uk/mirrors/www.bbcdocs.com/filebase/essentials/BBC%20Microcomputer%20Advanced%20User%20Guide.pdf>.
- ***The BBC Microcomputer User Guide***, by John Coll: BASIC, the VDU codes, `SOUND` and `ENVELOPE`: <https://stardot.org.uk/mirrors/www.bbcdocs.com/filebase/essentials/BBC%20Microcomputer%20User%20Guide.pdf>.
- ***The Advanced User Guide for the Acorn Electron***, by Adrian Dickens and Mark Holmes (1984), with the ULA's registers and what slows the 6502 down: <https://archive.org/details/acorn-electron-advanced-user-guide>.
- ***The Acorn Electron User Guide***: <https://archive.org/details/acorn-electron-user-guide>.
- ***The BBC Microcomputer Master Series Reference Manual***, parts 1 (<https://archive.org/details/bbc-master-reference-manual-part-1>) and 2 (<https://archive.org/details/bbc-master-reference-manual-part-2>).

Two mistakes in the first of them caught us. Its table of the latch's bits for scrolling has modes 0 to 2 and modes 4 and 5 the wrong way round ([chapter 7](07-hardware-scrolling.md)), and one page gives `OSFILE`'s address as `&FFCE`, which is `OSFIND`'s.

## The chips

- **The 6845**: Motorola's data sheet, and Hitachi's for the HD6845S: <https://cdn.hackaday.io/files/1670897148735776/6845.pdf>.
- **The SN76489**, with what's been found out since: <https://www.smspower.org/Development/SN76489>.
- **The SAA5050**, in outline: <https://en.wikipedia.org/wiki/Mullard_SAA5050>.
- **The 6522** has a chapter in the *Advanced User Guide*, and that's what this guide uses.

## The MOS from the inside

- **Toby Lobster's disassembly of MOS 1.20**, with every line explained: <https://tobylobster.github.io/mos/index.html>. When a book and the machine disagree, this settles it.
- **Acorn's Application Note 004**, *Tube Application Note* (12 October 1992), for the Tube's whole conversation.
- **J. G. Harston's documents**: <https://mdfs.net/Docs/Comp/BBC/>.

## The 6502

- **Easy 6502**, by Nick Morgan, to learn it in a web browser: <https://skilldrick.github.io/easy6502/>.
- **Every instruction, with its cycles**: <https://www.masswerk.at/6502/6502_instruction_set.html>.

## Other people's programs

- ***Elite***, taken apart and explained line by line by Mark Moxon, on the BBC Micro, the Electron and the Master: <https://elite.bbcelite.com/>. There's nothing better to read once you've finished here.
- **The Complete BBC Micro Games Archive**: <https://www.bbcmicro.co.uk/>. Play some, and work out how.

## Tools

- **BeebAsm**: <https://github.com/stardot/beebasm>.
- **b2** (<https://github.com/tom-seddon/b2>), **BeebEm** (<https://github.com/stardot/beebem-windows>) and **jsbeeb** (<https://bbc.godbolt.org/>), which runs in a web browser, for the BBC Micro.
- **Elkulator**: <http://elkulator.acornelectron.co.uk/>, for the Electron.

## People

- **Stardot** (<https://stardot.org.uk/forums/>), where everyone who still writes for these machines is.

[‹ Releasing](20-releasing.md) · [Contents](README.md)

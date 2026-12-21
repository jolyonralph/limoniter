## 0.25.1

- **Greaseweazle can curate the disks it reads**: tick **Curate** by the folder it saves in, and each file goes to `folder\machine\type`, such as `amiga\flux` for a flux image, `amiga\adf` for an ADF, `atari-st\st` or `c64\d64`, with the folders made as needed and raw flux of a disk it can't place in `unknown\flux`. Notes beside an image go with it, and the panel shows where the next read will go. Off unless you turn it on.
- **A curated archive folder** (Settings, Opening): one folder where ROMs, disk images and tape images are kept sorted as `machine\type\name`. Greaseweazle's **Curate** option writes into it (with none set, into the folder it saves in). And a ROM, disk or tape image opened from Downloads, the Desktop, a temporary folder, a CD-ROM or a USB key gets a bar offering to **Move** it into the archive (the tab follows) or **Copy** it, with its `.missing` notes and the like; a disk that can't be written to offers only Copy, and nothing is ever written over. **Don't ask for this file** is remembered.
- **Word for Windows 1 and 2 documents** (old documents reader): `.DOC` files that start with the bytes DB A5 open as pages, with paragraphs, bold and italic, centred paragraphs, headings, footnotes, header text and tables as real tables. Fast-saved files are followed piece by piece, so their text comes out whole and in order; fields show their results. Pictures are marked and noted, and underlining, fonts and sizes aren't carried over (the notes say so). Word 6, 95 and 97 to 2003 files are not read yet.

Limoniter 0.24.0 edits Markdown and RTF files as the pages they make, opens the files of the old word processors as pages, puts tabs, terminals and a machine's screen in windows of their own for a second monitor, and opens web pages from F9 in a Chrome or Edge window of its own. AI agents can work by rules and within limits, run as another user, and rebuild a Spectrum program from its tape. And LimAmp's Auto DJ becomes a DJ: it hears each song's beat, bars, key and phrases, beatmatches and blends from phrase to phrase with the equaliser and effects, suggests the best order with your say over it, saves DJ sets and exports the mix, all on a tab of its own.

Limoniter 0.25.0 makes music and runs more machines. There's a synthesizer, a piano roll that edits and records MIDI songs, and MIDI keyboards played straight into both and into the trackers. The compact Macintosh and the Acorn Archimedes are built in, with your own ROMs, along with the VZ200, the VZ300 and the Mattel Aquarius. GIFs and videos play, and can be cropped, trimmed and converted. The Greaseweazle window tells what an old floppy is and names it for you, and two more How To Code guides cover the Atari 2600 and the BBC Micro.

**Making music**
- **Synthesizer** (Tools, Music and sound): a tab for making and playing sounds with a six-operator FM synthesizer, from a MIDI keyboard, the computer's letters or the piano on the screen, over LimAmp or any other music if you like. **Simple** has six large knobs that work on any of its 14 sounds, and **Surprise me**; **Full** has the six operators as blocks to join by dragging. It reads DX7 sounds from `.syx` files, which come out close rather than the same. **Stop all sound** silences everything.
- **Piano roll** (**Edit in the piano roll** by a MIDI file's Play, or File, New, Music, MIDI song): every note drawn, and heard at once as you change it. Each track has its own instrument, level and pan: a General MIDI sound, a SoundFont's, the synthesizer's or one from the sample library.
- **Record what you play** (the red button, or Shift+Space): onto the chosen track, with pedals, bend and knobs, a count-in, a metronome, passes round a loop kept as takes, and the speakers' delay allowed for. **Keep what I just played** (Shift+Enter) saves what you played with nothing recording.
- **MIDI keyboards** (Settings, Sound): found as they're plugged in. **Assign controller**, then turn a knob to give it a control; pads play drums; and all of it is remembered for each keyboard. **Measure the delay** shows how long a key takes to be heard.
- **MIDI files play as they're written**, with every note at its exact time, on SoundFonts played whole. **Tracks** mutes any of them or lets you hear some alone.
- **SoundFonts inside a song**, if you choose: only the sounds it uses, or all of them, packed with nothing lost, so that a `.limsong` plays the same where nobody has them.
- **The trackers and MIDI**: play and write patterns from a MIDI keyboard, open a module in the piano roll, and make an Amiga or PC module from a piano-roll song, with what won't fit listed first.
- **Sounds made into samples**: **Make samples** turns any synthesizer sound into a tracker instrument, sample-library instruments or WAV files, and **Record** keeps your playing as a sample.

**Pictures and video**
- **GIFs** are shown moving, with play, pause and a step each way. **Crop, resize and trim a GIF** does so to a size or a shape, with every frame, time and loop kept, and shows the size in bytes before saving.
- **Videos** (MP4, M4V, WebM, QuickTime and Matroska) play beside their bytes, through the FFmpeg on your computer; Limoniter offers to install it, and shows the command first.
- **Convert videos** between MP4 and WebM, one or several at once, and **Make a GIF from a video**, choosing the clip, its size and its colours.

**New machines built in**
- **The compact Macintosh**: the 128K, 512K, Plus, SE and Classic, with your own ROMs. F9 on a floppy's or a hard disk's image runs it in a panel beside the file, with sound, drives that read, write and format, and a debugger. Retro, Apple, Macintosh switches one on with no disk.
- **The Acorn Archimedes**: an A310 with your own RISC OS ROMs. F9 runs RISC OS floppies, ARM source and BBC BASIC V; files can be added to RISC OS discs, changed and deleted, keeping their types and dates.
- **The VZ200 and VZ300, and the Mattel Aquarius**, with your own ROMs, their BASICs listed and typed as text, and their tapes. **The Enterprise 64 and 128** run in Limoniter's window through ep128emu, and the **SAM Coupé's** discs in SimCoupé or MAME.

**Acorn's 8-bit machines**
- **BeebAsm source** is built by Limoniter's own assembler, and F9 runs the disc it describes. BBC BASIC's inline assembler is coloured and checked, and hovering explains the MOS calls and the hardware.
- **Mode 7 teletext editor** (Retro): type and draw pages with their control codes, and save them as `.tti`, screen bytes or a BASIC program.
- **A 6502 second processor** for the built-in BBC Micro and Master, **sideways ROMs** made, checked and run, the Atom's tapes as sound, joysticks on keys, and tapes and discs saved back.
- **Rebuild a program** takes programs from the BBC Micro, Electron and Atom as well as the Spectrum.
- BeebEm, Elkulator and MAME can be used beside b2.

**How To Code**
- **The Atari 2600** in 17 chapters with 19 example programs, and **the BBC Micro and the Electron** in 21 chapters with 21 programs, in Help and on the website, free to use (CC0).

**Old floppies (Greaseweazle)**
- **Identify this disk** reads a few tracks and says what it is, from PC, Amiga and Atari ST to Macintosh, BBC Micro and HP 150. Reading a disk does that first by itself and needs no file name typed: **Name this disk** offers its label, or its one program or file, when it's been read, and never writes over a file.
- **3-inch disks**: the Spectrum +3's, the Amstrad PCW's (180K and 720K) and the Amstrad CPC's (data and system) are read into `.dsk` files, the kind their emulators open, and `.dsk` files are written back to real disks. The HP 150's disks, one-sided and double-sided, and the Macintosh's 400K and 800K ones are in the list of kinds too, and Commodore 64 disks are easier to find in it. F9 on a flux image runs the disk decoded from it, as F9 on the disk image would.
- After **Identify this disk**, **Read the disk** uses what it found instead of looking at the disk again.
- **Damaged files named**: when a read leaves sectors that couldn't be read, the summary says which files they spoil ("2 sectors missing: these files are damaged: …", and when a folder, the root, the bitmap, the FAT or the directory is hit), on Amiga, PC, Atari ST, Commodore 1541, 1571 and 1581 disks and the 3-inch +3, PCW and CPC ones. The disk browser marks those files, saying why when you point at them, and keeps knowing: the list stays in a small `.missing` file beside the image. Flux images and ImageDisk or Teledisk images with sectors that never read are marked the same way.
- **Copy protected Amiga games from flux**: tracks a game wrote its own way (its own sync, a long track, its own layout) are kept as they are in an extended ADF, the kind UAE, FS-UAE and PUAE run, and F9 on the flux image runs that. Identify says when an Amiga disk has such tracks, and reading its sectors then reads its flux and makes the extended ADF itself. A disk with weak bits, which no ADF can hold, is said to need its `.scp`.
- **Sectors got back**: a sector no revolution reads cleanly is put together bit by bit from the majority of its readings, or, where they disagree on only a few bits, from the one way of those bits that passes its checksum; **Combine with another read...** in a flux disk's view takes each sector from whichever read of the disk has it. Each sector got back says how (Amiga and IBM MFM disks).

**Spreadsheets**
- **Lotus 1-2-3 worksheets** (`.wks`, `.wk1`, and Symphony's `.wrk` and `.wr1`) open in the data viewer like spreadsheets: words, numbers, dates and times, percentages and decimals as their format byte says, and each formula's last worked-out value, with the formulas themselves written out in 1-2-3's own notation (`@SUM(A1..A5)`) on a second **Formulas** sheet. Save as CSV can also write a `.wk1` of the rows shown. The later `.wk3` and `.wk4` files aren't read yet.

**Windows that carry on while you work**
- **Greaseweazle, the serial monitor, the EPROM programmer and Read a tape recording dock as panels**: drag one against the left or right side of Limoniter's window by its title bar, and it stays there as a panel while you work in your tabs. **Float as a window** undoes it, and each is docked where it was the next time.

**LimAmp and Auto DJ**
- **Beatmatched joins sound clean**: the speed is changed in a new way, **Steady**, **Crisp** or **Turntable**, chosen for each join.
- **Rate transitions** from 1 to 5 stars: Auto DJ plays those you liked again, and finds another way where you didn't.
- **A time bar** says how long the whole list plays for and when it will end. **Slow songs are no longer counted at double speed**: songs analysed before are analysed again the next time they play.
- The 1970s display's tape deck has a **ZERO** button, and its rewind stops at 000.

**Game controllers**
- **USB pads and joysticks** work with the built-in machines (the Spectrum's Kempston joystick, the ZX80, ZX81, Jupiter Ace, BBC Micro and Master, VZ, Aquarius, Atari 2600 and Vectrex), with the Amiga, Atari ST and C64 in Limoniter's window, and as the RetroPad of the consoles there. In **Controls…**, click a control's game controller box and press a button or push a stick or hat: no layout is assumed, so any pad works, its buttons named by number as Windows' Game Controllers settings shows them. Any button can be one of the machine's keys too. A stick moves the BBC Micro's and the Vectrex's joysticks as far as it's pushed. Pads are read by the helper, limoniter-retro, from version 0.1.3 (Get an emulator downloads it).

**Languages**
- Each language is fetched from limoniter.com when you choose it and kept for working offline, so languages and corrections come without a new Limoniter. The program is smaller for it.

**Mended**
- A click in a tracker is no longer lost when something new is drawn above it at that moment.
- A machine running in Limoniter's window (PUAE's Amiga, VICE's C64 and the others with a keyboard) has every key once its screen is clicked, its function keys too: Limoniter's own shortcuts, such as F1 for the command box, wait until something else is clicked. Its Memory and Options show under the screen again, rather than below the foot of the panel, and **Hold the mouse** keeps the mouse in the window as the machine's own, as WinUAE does, until F12 or the middle button.
- The built-in Atom starts instead of waiting for a printer, fast tape saves on the BBC Micro are whole, and the built-in Atari 2600 no longer loses a line when a WSYNC ends on a line's last cycle.
- **AMOS memory banks** (open a `.abk`, an `.abs`, or an AMOS program that has banks): a folder for each bank, holding what it is. Sprites and icons come out as PNGs, one each (with the hot spot noted in the file) and a sheet of them all; packed screens (Pac.Pic.) as a PNG, HAM and extra half-brite included; samples as WAVs, named, at their own rate, and they play; tracker banks as their `.mod`; AMAL programs and Resource messages as text. Every bank also comes out whole as a `.abk`, and what Limoniter can't read yet (AMOS's own Music, Resource's images, data banks) as its bytes, in hex. Add a PNG (as a screen, a sprite or an icon), a WAV (as a sample), a module or a bank file with Add, take a sprite, sample or bank off, and rename a sample. A program's banks are kept when its listing is tokenised again.

**Also in 0.25.1**
- **Mega Drive cartridges named `.md`**: a file ending in `.md` whose bytes are a Mega Drive cartridge opens in hex, as a `.gen` does, not as Markdown, with a preview of its header: the console, copyright and date, domestic and overseas titles, product code, the checksum stored and worked out (and whether they match), the I/O devices, ROM, RAM and save RAM ranges, regions and size. F9 runs it on the Mega Drive core. A Markdown file that merely says SEGA stays Markdown. (Interleaved `.smd` files aren't read yet.)

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

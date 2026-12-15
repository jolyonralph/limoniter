Limoniter 0.23.0 is the retro release that reads from paper: a 1980s magazine's scanned type-in listing read into a program that runs. It also brings a software catalogue (ZXDB, the TOSEC and No-Intro lists, Atari Legend, the demoscene archive and your own collection), the BBC Micro, BBC Master, Acorn Electron and Acorn Atom built in, every target machine running from F9, tapes on the 128K with a bar for each file, Wi-Fi USB sticks and SD cards as devices, BIOS files fetched when they're missing, and LimAmp playlists that follow a folder. Every new piece of text is in German, French, Italian and Spanish too.

**Load from paper**
- **Retro, Load from paper** (or just open the PDF): a magazine's scanned PDF opens in a tab of its pages, read by Limoniter's own PDF reader (JPEG, fax, JBIG2 and JPEG 2000 scans, broken files rebuilt). Draw boxes round a listing's parts in the order they're read, across columns and pages.
- **Read in the machine's own print**: a listing printed by a Spectrum or a C64 is matched against the machine's font, cell by cell, with the slant, rows and the printer's dot found from the page. Limoniter then learns the printer's own letters from what the BASIC is sure of, and puts right what the BASIC says a character must be (`RE5TORE` is RESTORE). On a whole issue checked against its typed-in tapes, 92% of characters are read right. Typeset listings can be read by your own Claude Code or Codex instead, or both, with the differences marked.
- **Review only the doubts**: each printed row's scan sits above its text, doubts tinted, lines the BASIC won't take in red, F8 for the next doubt. What you correct teaches Limoniter that printer's letters, and the boxes not yet reviewed are read again.
- **Make the program** opens the checked listing in a tab, where F9 runs it; Save as .tap writes it out. The Contents tab names the issue from ZXDB and lists its type-ins, with a LOAD button that fetches ZXDB's typed-in tape where there is one.

**The software catalogue**
- **One panel for every catalogue** (File, Open retro, From the software catalogue): **ZXDB**, the open database of Sinclair software, fetched when you ask and kept on your computer; **TOSEC** and **No-Intro** checksum lists; **Atari Legend** for the Atari ST; the **demoscene archive** (Pouet and scene.org, a file fetched only when you open it); and **your collection**: folders of your own tapes, disks, snapshots, cartridges and ROMs, zips included, matched by checksum.
- **Entry pages** with screens, authors and publishers, releases, files with Open, Run and Send to device, magazine references with their pages, related titles and remakes. Programs whose owners don't allow them to be given away offer nothing to fetch.
- **Files recognised**: a tape, disk or snapshot you open that a catalogue knows says so above it, a tape read from a recording is named after its entry, and AI agents can search the catalogue too. Each source is credited wherever it's shown.

**Machines**
- **The BBC Micro (Model A and B), BBC Master 128, Acorn Electron and Acorn Atom built in**, in a panel beside the file, as the Spectrum is: BBC BASIC listings, discs (.ssd, .dsd), UEF tapes, 6502 source assembled for the BBC, Atom BASIC and .atm programs, with mode 7's teletext, the sound chip, tapes, discs through the 8271 or 1770, and the debugger at a program's lines. Acorn's ROMs are chosen once, or fetched with Get BIOS files.
- **A Machine list on the running machine's panel**, beside mute, pause, BREAK and restart: switch a BBC program between the Model B, Model A, Master and Electron, the Spectrum between 48K, 128K and USR 0, or an in-window core between the machines it offers (the C64's models, the Amiga's, the Atari 8-bits', the MSX's and others). The program starts again on the one chosen.
- **Every target machine runs from F9**: the BBC Micro (b2), the Apple II (AppleWin) and the classic Mac (Mini vMac) in Limoniter's window through their libretro cores, and the Oric-1 and Atmos in Oricutron. A test keeps every target machine runnable.
- **Get BIOS files** (Retro, Set up): BIOS and ROM files that a core or built-in machine is missing are downloaded from RetroBIOS, after an "I understand" box the first time, since such files aren't always free to use and checking that you may use them is up to you. Every file is checked by its SHA-1, and programs are never downloaded. Several Kickstarts can be kept, with the one the Amiga starts with chosen.
- **ROMs you choose are kept**: a ROM chosen from Downloads, the desktop or a USB stick is copied into Limoniter's own folder, so tidying Downloads doesn't leave a machine without its ROM.
- **New BASIC files draw something**: a sine wave on the Spectrum, lines from the middle on the Next, a rose on the BBC, a Lissajous figure on the ZX81, a spiral in OpticBASIC, colour diamonds on the C64, rings of blocks on the ZX80 and a diamond of stars in the Jupiter Ace's Forth.
- The Jupiter Ace takes typed lines at its editor's own pace, so no key is lost.

**Tapes and devices**
- **Tapes on the 128K**: a tape runs in the built-in Spectrum on the 48K, the 128K or in USR 0 mode, as you choose, or as the tape's TZX hardware block or the catalogue says. While it loads, the tape's list shows a **bar beside each file** and highlights the one loading. The ROM's loads go in at once; **Real speed** loads as the machine would, stripes and sound.
- **Wi-Fi USB sticks** as Send to device targets: a Raspberry Pi Zero W or Zero 2 W plugged into a Gotek (or anything that reads a USB stick) shows a disk image as the stick. Sending puts the file in the image and hands the stick back as if it had been pulled out and plugged in again. Limoniter can set the Pi up, showing what it would change first.
- **FlashAir Wi-Fi SD cards** in a machine's SD slot, sent to by the card's own upload page and checked afterwards.

**Music and writing**
- **LimAmp playlists follow a folder**: drop a single folder on a playlist (or use Add a folder) and music put in the folder later joins it at its place by name, while music taken away leaves. Tracks you removed by hand stay out. Stop following is in the list menu.
- **The music preview's Decade display** shows a track playing in LimAmp, from LimAmp's own sound, and its buttons work LimAmp.
- LimAmp's **Light skin** is tidier, and docked, LimAmp is always the outermost panel.
- **Rhymes and Thesaurus in the right-click menu**: in song lyrics, screenplays and a manuscript's chapters, a selected word's menu offers its rhymes (Ctrl+F7) and the thesaurus (Shift+F7).
- A sound file's cover pictures can be scaled to 500 pixels.

**Projects**
- **Switch to no project** (Project menu, or **No project** on the project bar): the project in front goes behind, still open with its tabs, and a file made then belongs to no project. Click the project on the bar to bring it back.

**Fixes**
- Typing into an empty tag field (an MP3's album, say) no longer loses the keys after the first letter.
- An AI agent's checkpoint leaves out files Git can't read (a link from Linux that Windows can't open) instead of failing.
- The 1970s deck winds its tape over music playing in LimAmp.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

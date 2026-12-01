## What's new in 0.19.1

Limoniter 0.19.1 makes MOD files play in tune, adds a page for managing Audioscapes with tracker modules to find online and hear first, plays modules smoother if you like, and makes autosave work as VS Code's does. Limonite Paint can convert a picture to another machine's format.

**Music**
- **MOD files in tune**: ProTracker modules played about a sixth of a semitone sharp. They now play at the PAL Amiga's clock with ProTracker's own period table, as an Amiga (and libopenmpt) plays them.
- **Module playback** (Settings, Appearance, and a **Sound** menu in the module player): **smoother samples**, **stereo brought in** from an Amiga module's hard left and right, **8-bit hiss softened**, and **a small room** around the sound. Each can be turned on or off; with all four off a module plays exactly as the tracker played it.

**Audioscapes**
- **An Audioscapes page** in the Themes box: every Audioscape with its tracks and the themes using it. Make a new one with a name, copy, rename (the themes follow) and delete (it says which themes lose it), and give one to several themes at once. It opens at the selected theme's Audioscape.
- **Find modules online**: search Modland's archive by title, author or tracker, hear a module first, and add it to the Audioscape. Modules are the work of their authors.
- **Preview** an Audioscape, or one track, while editing it. Hearing a track or module first pauses the Audioscape that's playing, which carries on after; a preview stops when its box closes.
- **Open a theme's files**: a theme's picture, and each track (right-click), open in a tab as any file does, or show in the file manager.

**Limonite Paint**
- **File, Convert to…**: the picture in front converted to another machine's format (an Amiga picture to the Next, say) as a new, untitled picture, with the fit, dither, palette (including the picture's own) and a preview. Pixels keep the shape they had on screen.
- **Choose the part that shows**: when a picture is bigger than the page (Fill, or Actual size), scroll bars beside the preview, or dragging it, choose which part.

**Themes**
- **New theme from a picture** makes document themes; tick **Also make a window theme** for one that goes with each, linked to it.

**Autosave as VS Code has it**
- **After a delay** now counts from the last change, so a file saves once you stop typing, and the delay starts at a second.
- **Only files in the open folder**, a new choice, and a project's `.vscode` settings for saving with errors, the folder's files only, and keeping unsaved files when quitting.
- Saving on changing tab or leaving the window formats the file first if Format on save is on, and pages from the live server reload after an autosave.

**Fixes**
- **The Retro menu's tools** (the converters, sprite, tile and screen editors, sound effects, Ripper, the hardware guides, the early computers' programs) work with no file open, as do Compare, Merge, Assemblers, Compilers, the Git wizard and the colour tags.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

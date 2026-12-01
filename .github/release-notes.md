## What's new in 0.19.0

Limoniter 0.19.0 brings **Limonite Paint**, a pixel editor in the style of Deluxe Paint, with modern layers. It paints for each retro machine within that machine's limits: Amiga, PC, arcade, C64, Spectrum and Next. It opens and saves IFF, OpenRaster and the usual picture files, and makes icons and favicons too. Themes can now have a picture behind the text and music of their own, called an Audioscape, which fades as you change tabs. Every picture converter has seven more dithers. The editor adds word highlighting and completion, a proper sort, tag lists, file encryption and two more regular expression syntaxes.

**Limonite Paint**
- **A New picture box** (Tools, Limonite Paint, or File, New as, Picture) with presets for each machine: **Amiga OCS/ECS** and **Amiga AGA** (lo-res, hi-res, interlace, Super-Hires, Productivity, Extra Half-Brite, HAM), PC **CGA, EGA and VGA**, **Arcade**, **C64**, **Spectrum** and the **Next**, and a **Modern** machine for icons. Each preset shows its size, colours and pixel shape, and a **Depth** box sets the bitplanes an Amiga picture uses. A note says how the mode builds its picture: planar, chunky, or cells with attributes.
- **Layers**, with opacity, blend modes, hide, lock and merge, in an **OpenRaster** (`.ora`) file. A History panel with undo and redo.
- **Tools**: brushes you pick up from the picture (and stretch, turn, flip and keep), continuous and dotted freehand, lines, curves, and rectangles, circles, ellipses and polygons that cycle between outline, filled and both, fill, airbrush, text with a font box, and the brush selector.
- **Aids**: symmetry, a magnifier, and a grid with snap and an **isometric** option. Keys are the single letters Deluxe Paint users know.
- **Palette editing** with a colour picker held to the machine: only the levels the machine has, and its own colour list where it has one.
- **Each bitplane as its own layer**: draw on one plane, show one alone, and clear, invert, copy or swap planes.
- **Load a picture into the open picture**: open a picture while Paint is in front and choose how to fit it to the page (with a border, filled or stretched), the dither, and the palette, with a live preview. **Picture, Reduce colours** cuts a picture to a number of colours or bitplanes, and **Increase colours** adds palette places without changing how it looks. Previews have a magnifying glass.
- **Files**: IFF ILBM and PBM (keeping colour cycling, masks and other chunks), PNG, JPEG, BMP, **WebP**, ICO and OpenRaster, and a raw export for programmers (interleaved or chunky, with the palette and as assembler source).
- **Icons and favicons**: **File, Export, Icon set** makes a favicon set (a multi-size `.ico`, the PNGs, `apple-touch-icon.png`, `site.webmanifest` and the `<link>` lines to paste), a Windows `.ico` and a macOS `.icns`. Layers named for a size ("32") are used as that size.

**Dithers**
- Every picture converter (Amiga, Atari ST, C64, Retro, Next tiles and sprites, the bitplane tool and Paint) offers **blue noise**, **void-and-cluster**, **Atkinson**, **Stucki**, **Jarvis–Judice–Ninke**, **Sierra** and **Ostromoukhov** besides ordered and Floyd–Steinberg, each with a hover note.

**Audioscapes**
- **Music for a theme**: an Audioscape is a named list of music (MP3, Ogg, FLAC, WAV, AIFF and tracker modules) that any document theme can be linked to, built-in themes too. It plays while that theme is in front, **fades between themes**, and fades out for a theme with none. Turn it on in Settings, Appearance.
- **A player in the status bar**: the track's cover art, title, artist, the time and a bar to seek, **previous, pause and next**, repeat (none, all or one), shuffle, and **Pause when Limoniter isn't in front** for this session. The media keys work it, and a pause is remembered between runs.
- **Ambient tracks** can be downloaded (checked on the way) and heard first, and made into an Audioscape each. Their music is credited as "Made with Suno".

**Themes**
- **A picture behind the text** (backdrop) for any document theme, with strength, brightness, contrast, saturation, blur, tint and position, as Fill or Fit. **Keep the writing readable** holds it back until the text reads on every part. Five example themes with free pictures are built in.
- **Themes made from a picture**: View, Theme, New theme from a picture finds its main colours and makes a dark and a light theme, with readable text. Swap the background and accent, or shuffle.
- **Built-in themes are locked.** Right-click one for Edit, Use for documents and **Make a copy to change**. Backdrops survive an older Limoniter rewriting the settings.
- **A window theme to go with a document theme**: the window fades over a third of a second as you change tabs.
- **Look for a project**: a document theme of its own, and pictures behind the Project and Functions panels. A single file can have its own theme from its tab's menu.
- **One colour box** everywhere in Limoniter: a square and sliders, hex typed in any form, copy as `#hex`, `rgb()`, `$0RGB` and more, and the last colours chosen.

**Window**
- **File tabs on one row that scrolls**, with ‹ › buttons and a list of every open file; switch it off in View or Settings to wrap the tabs again.
- **Terminals kept with a project** open again with it, with their start command. Closing a project asks what to do with its tabs.
- Dialog title bars now fit their boxes.

**Editing**
- **Every copy of the word at the cursor** is marked in the view and the document map. **Word completion** from the file and the other open files (Ctrl+Space, or as you type).
- **Sort lines** by a column range or a delimited field, with more keys, as numbers or by length, plus Remove duplicate lines, Delete blank lines, Reverse and Shuffle.
- **Tag lists** (View, Panels): lists of things to insert with a double-click, such as HTML tags, entities and keywords. A list is a plain file, and a project can have its own.
- **Encrypt with a password** (File, This file): AES-256-GCM, with the key from Argon2id. The password is asked for when the file opens and is never kept.
- **Regular expression syntaxes**: Find and Replace can read Perl (as before), **UltraEdit** (`%`, `^p`) or **Unix** patterns.
- **Comparing**: folder comparisons can **ignore changes older than** a time, **update as files change**, and **choose what the AI changed** since the last copy.

**Fixes**
- **Language servers found outside the PATH**, such as an npm install, so Intelephense is no longer reported as missing when it's there. When a server is installed but fails, the bar says why.
- **The update check** runs at each start, and every six hours while Limoniter is open.
- **Kickstarts** are read from MAME zips, including ROMs split into chips.
- The cursor no longer vanishes in dialogs over Paint.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

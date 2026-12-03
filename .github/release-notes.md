Limoniter 0.19.4 lets Limonite Paint's cell machines keep each cell's INK and PAPER, with a raw bitmap view, inverting and swapping cells and a one-off Normalise, and adds the early arcade boards and Workbench icon presets.

**Limonite Paint: cell machines**
- **Each cell keeps its INK and PAPER**: an opened Spectrum, Timex, C64 or MSX screen saves back byte for byte, a cell of one colour keeps its hidden INK, and painting a cell keeps each colour in its role.
- **Cell colours and Bitmap** rows in the Layers panel: hide the colours to see and paint the raw bitmap (the left button sets bits, the right clears them), or hide the bitmap to see the attributes alone.
- **Invert the cell's pixels** and **Swap INK and PAPER, keeping the look**: `x` and `X` in cell mode, Ctrl+right-click on a cell, or the Picture menu for every cell the selection touches.
- **Normalise the cells' colour order** (Picture menu) now runs once over the whole screen, the lower colour number becoming each cell's PAPER, and changes no pixel.
- **Paint cell colours** is ticked while it's in use, and the title bar says what it paints: INK with the left button and PAPER with the right, or on multicolour cells the colour chosen with 1, 2 and 3 (the bit pairs 01, 10 and 11).
- Painting cell colours with the bitmap hidden no longer writes the attributes view's pattern into the picture.

**Limonite Paint: more presets**
- **The early arcade boards**: a black and white bitmap on an upright screen, the same under coloured film (one colour to each 8 lines), a colour PROM (16 of 256 colours, 3 and black to each 8x8 tile or 16x16 sprite), and 16-colour palettes of 12-bit colour.
- **Workbench icons**: presets for every kind (classic, NewIcons, GlowIcons, OS 4 PNG); a `.info` opens on the right one and saves as its own kind first.

**Fixes**
- Nudging a selection with the arrow keys keeps part-transparent pixels part-transparent.
- The Atari 2600 and 8-bit palettes in Palettes… are the colours Limoniter shows those machines in.
- The Audioscape page's list of themes is grouped by folder.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

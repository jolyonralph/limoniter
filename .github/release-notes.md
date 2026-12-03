Limoniter 0.19.5 brings tile maps into Limonite Paint, painted with each machine's own pens, the consoles' palette banks and presets, the Spectrum screen designer and the Next Layer 2 painter folded into Paint, palette files in every format matched to each machine, and a Please wait box when opening takes a while.

**Limonite Paint: tile maps**
- **Tile maps and CharPad projects open in Paint** (`.ltm`, `.ctm`, or File, New tile map), each map layer a Paint layer, painted with all of Paint's tools; a tile changes everywhere it's used (or, switched off, the place painted gets its own).
- **Painted with the machine's pens**: on a C64 multicolour map the toolbox holds Background, Multicolour 1, Multicolour 2 and the character's colour (00, 01, 10, 11), and painting sets those bits; hires, ECM, bitmap modes, the Spectrum's INK and PAPER and the consoles' palettes have their own. The pens' colours are set in one place, the **Colours** section: the shared colours, and each tile's or character's own in a grid laid out as the tile, with a Multicolour switch per character.
- **The Tiles panel**: place, fill, pick, copy and stamp tiles; flip, turn, invert and tidy; **New tile**; the tile and character under the mouse shown. Double-click a tile to paint it large, with **Close tile, return to map**. A faint tile grid and alternate tiles shaded.
- **Tile sets** saved and loaded on their own (`.lts`, PNG sheets, raw and `.64c` charsets, another project's tiles), replacing the set or added to it, with whatever doesn't match the map listed first.
- The cursor takes the shape of the picture's pixels (twice as wide on C64 multicolour).

**Limonite Paint: the consoles**
- **Palette banks**: each tile takes its colours from one of the machine's palettes, the cell grid showing which.
- **Presets** for the NES, Game Boy and Game Boy Color, SNES (mode 1 and mode 7), Master System, Game Gear and Mega Drive / Genesis, and the 16-colour arcade boards given their banks; a picture loaded into them finds its palettes and dithers each tile within its own.

**Limonite Paint: the Spectrum and the Next**
- **Everything the Spectrum screen designer did** is in Paint: text in the 48K ROM's letters at a cell as PRINT AT puts it (or with INK only), the attribute lock, cells selected, copied, cut, pasted and flipped with their colours, the screen scrolled a pixel or a cell at a time, and the AT row, column and addresses under the mouse.
- **Everything the Next Layer 2 painter did** too: its 9-bit palette and `.nxp` files, and `.nxi`, `.sl2`/`.slr`, BMP, PNG and a `.nex` that shows it, byte for byte as before. Both old tools' menu items now open Paint.

**Palettes**
- **Palette, Load palette file…** in every mode reads GIMP, Lospec `.hex`, `#` lists, Paint.NET, Adobe `.ase` and `.aco`, JASC, Photoshop `.act` and more, and fits the colours to the machine: snapped to its levels, distinct colours from its list, palette banks filled in order, HAM re-encoded, a fixed palette shown with the nearest colours. **Save palette…** writes `.gpl`, `.pal`, `.act`, `.hex`, `.ase` or source.

**Please wait**
- Opening something that takes a while (a large file, picture or tile map) shows a small box saying what's happening, with a bar as a project's large files come back; the Explorer reads folders in the background.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

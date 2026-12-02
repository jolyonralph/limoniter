Limoniter 0.19.3 gives Limonite Paint layer masks, more ways to select, an Effects box, palette tools, dither painting, a see-through background and many more files, and gives themes folders and several backdrop pictures; and colour swatches open again when clicked.

**Limonite Paint: layers and selections**
- **Layer masks** (Layer, Mask, or the Mask button under the Layers panel): show all, hide all or from the selection; painted with any tool (white shows, black hides, grey blends on true colour and HAM pictures); turned off, applied or deleted; kept in OpenRaster files.
- **More ways to select**: Shift adds and Alt takes away with every selection tool; invert the selection; select the colours not in the palette, the see-through pixels or the layer's pixels; copy or cut to a new layer; drag a closed lasso's points; a tolerance for the magic wand; the arrow keys nudge the selection (Ctrl+arrows the layer), Shift for ten.

**Limonite Paint: effects and palettes**
- **Effects…** (Picture menu, Ctrl+E): brightness, contrast, saturation, hue, gamma, blur, sharpen, sepia, colour levels and invert, and Displace, Glow, Ripples, Speckles, Texture, Dehaze, Pixelate, Emboss, Edge detect, Posterize and Noise, with a live preview, kept to the palette on indexed pictures. **Remove stray pixels** fills lone pixels and tiny islands.
- **A Palette menu**: **Adjust these colours** turns several chosen colours at once (hue, saturation, brightness, contrast, Spread, Reverse); **Palettes…** is a library of 30 palettes, the machines' own and pixel artists' freely published ones (DawnBringer, PICO-8, Endesga, Resurrect 64, Sweetie 16 and more).
- **Dither painting** (i, Shift+I to invert): every tool paints through a pattern fixed to the page, Bayer at every level, lines, checks or your own, and Fill can mix two colours.
- **A see-through background**: a New picture can start see-through, shown as a checkerboard, and saving asks whether to flatten it onto a palette colour, keep it see-through, or save a **sprite and a mask**.
- **Normalise the cells' colour order** (Mode menu, on the cell machines): the lower colour number is each cell's PAPER in the saved file.

**Limonite Paint: more files**
- Amiga **Workbench icons** (all four kinds), **Photoshop PSD** with its layers and Atari ST **Degas** pictures opened and saved; **Aseprite**, NEOchrome and **SHAM** pictures opened; saving straight into an **Amiga disk image**; and SHAM, Amiga hardware **sprites**, **SVG** and **PDF** exported.

**Themes**
- **Theme folders**: Default holds Limoniter's own themes; make, rename and delete your own folders and drag themes into them; one set of folders for document and window themes, shown as submenus wherever themes are offered.
- **Several backdrop pictures** in a theme: each new tab takes the next picture, which then changes every few minutes, at start, never, or **with the Audioscape's tracks** (a picture can be given to a track), shuffled or in order, fading from one to the next.
- **New theme from a picture** can link the document theme to the existing window theme that looks closest to the one it would have made.

**Fixed**
- **Colour swatches open again when clicked**: since 0.19.0 a click on a colour swatch did nothing, so a theme's colours couldn't be changed.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

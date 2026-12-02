Limoniter 0.19.2 brings the cell machines to Limonite Paint (the Spectrum, Timex, C64 and MSX with their colour clash), HAM and HAM8 pictures, the historic PC graphics cards from Hercules to VGA, crop and resize, much faster big brushes, and a Convert to that can zoom, keep a picture's shape, adjust it first, and go greyscale.

**Limonite Paint: cell machines**
- **The Spectrum, Timex, C64 and MSX** switched on, painting within their cells: choose what happens on a clash (the new colour wins, the old one stays, or the nearest), see the cell grid, paint a cell's colours directly, and view the attributes alone.
- **Their files**: Spectrum `.scr` and `.tap`, Timex hi-colour, C64 Koala, Art Studio and Advanced Art Studio, MSX `.sc2`, read and written.
- **Converting** to a cell machine keeps to its cells, with the Spectrum's BRIGHT and the C64's shared background chosen for you or by you.

**Limonite Paint: HAM and HAM8**
- **HAM6 and HAM8 pictures** are painted in true colour and turned into HAM by an encoder that finds the best base palette (quick while you paint, best when you ask: Picture, Re-encode HAM). Opening one asks whether to edit it as HAM or as true colour. **Edit HAM values** works on the values themselves.
- **Every HAM mode**: OCS HAM6 interlace, AGA HAM6 and HAM8 in lo-res, hi-res and super-hi-res, interlaced or not, each saved with its own display mode.
- **Any colour** on HAM and true colour pictures: a **Colour…** button under the colour indicator, a row of recent colours, and an eyedropper that picks the exact colour.
- While a stroke is painted on a HAM picture it shows in its own colours; the HAM result is worked out when the mouse is let go, so painting stays quick.

**Limonite Paint: the historic PC cards**
- **New presets**: Hercules (green, amber and white screens) and Hercules InColor, CGA hi-res, mode 5 and the 160x100 16-colour trick, CGA composite colour, IBM PCjr and Tandy 1000, Plantronics ColorPlus, Amstrad PC1512, Olivetti M24, EGA mono, MCGA, and VGA modes 11h and 12h.
- **PCX** files (PC Paintbrush, every kind from 1-bit to 24-bit) and **BSAVE** screen dumps from BASIC, read and written.
- **CGA composite**: a 1-bit picture shown as an NTSC monitor turns it into colours, with an artifact-colour ink that paints them.

**Limonite Paint: more**
- **Crop to selection**, **Crop to the picture**, **Resize…** (by pixels or %, keeping its shape, Nearest, Bilinear or Lanczos) and **Canvas size…** (with where the picture stays) in the Picture menu, each one undo step, keeping to the machine's limits.
- **Big brushes are much faster**: a 128-pixel brush on a 1920x1080 true colour picture went from about 9 ms a step to about 1.3 ms.
- **Shared palette** (Picture, Shared palette…): one palette made for two or more pictures, saved as GIMP, Microsoft, Photoshop or assembler palette files.
- **A palette from a file** when making a new picture or converting one, and **Greyscale** for a new picture.
- The colour box for OCS/ECS and other machines with few levels shows only the colours the machine has, in bands.

**Convert to**
- **Resize**: the picture at any size from 1/16 to 16 times, with a zoom slider beside the preview (and the mouse wheel), moved to show any part of it.
- **Keep its shape**: at Actual size and Resize, a picture keeps its shape on a machine whose pixels aren't square.
- **Adjust first**: saturation, contrast and posterize before the colours are matched, so a picture for an 8-bit machine dithers less messily.
- **Greyscale**: the picture made grey and given the greys that suit it best; on machines that pick from a set, its greys, and if you like its nearly greys such as cream and brown.
- Machines that choose their colours from a set (the BBC Micro, CGA, EGA, the Atari 8-bit) no longer pick the same colour twice.

**Themes**
- With **Also make a window theme** ticked, the window shows the window theme being made from a picture.

**Settings**
- A **Sound** page holds the Audioscape and module playback settings, and the Close button no longer runs over the box's edge.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

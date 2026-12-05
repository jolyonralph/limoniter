Limoniter 0.20.1 makes the Spectrum Next a live drive on your desktop, installs NextSync onto the Next's SD card for you, adds Save all and Reopen closed tab, checks the keymap presets against the real editors' keys, and fixes a handful of things found in 0.20.0.

**The Spectrum Next**
- **Install NextSync on the Next's SD card** (Run menu, or the Next's device in Manage devices): with the Next's card in this computer, Limoniter downloads Jari Komppa's `.sync` (NextSync 1.2, its checksum checked) and Julien Clauzel's `.sync5` (the newest ZX-Next-Unite release), writes them to the card's `dot` folder, and puts this computer's address in `nextsync.cfg`, so `.sync` and `.sync5` find Limoniter without typing it. Files already there are kept as `.bak`; Eject afterwards.
- **The Next as a live remote drive**: with `.sync5` running on the Next, its card appears in Limoniter as a remote folder: browse it, open a file, edit it and save it back, checked by CRC-32, make, rename and delete. Send to device puts a file straight onto the card and checks it; files sent from the Next with `.sync5 -send` arrive in a folder you choose and open in tabs. The classic `.sync` fetch works as before.
- The NextSync device box links to where `.sync` comes from.

**Editing**
- **Save all** (File, Ctrl+K S) saves every changed file, asking for a name for each new one.
- **Reopen closed tab** (File, Ctrl+Shift+T), with a list of recently closed tabs: each comes back at the same place, in the same view.
- **Test** moves to Ctrl+; A, VS Code's Run all tests, so Ctrl+Shift+T can reopen tabs as it does there.
- **Keymap presets checked** against UltraEdit's, Notepad++'s, Sublime Text's and IntelliJ's published default keys, with Delete line, Save all and Reopen closed tab where each editor has them; F9 stays Run in every one.

**Fixes**
- The ribbon's More drop-downs now follow your profile.
- Coming from UltraEdit reads real wordfiles properly.
- The GeoJSON feature editor's property boxes show their text whole.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

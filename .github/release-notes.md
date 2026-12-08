Limoniter 0.21.0 is the retro music and games release: a tracker in the look of ProTracker and a chip tracker for nine machines' sound chips, a sound editor, a sample library, MIDI files made into modules, chip music from the C64, ST, Spectrum and more, Save as audio in every old format, LimAmp (a Winamp 2 style player that loads classic skins), Audioscapes, Spotify and Now playing in the status bar, a platform game kit whose games are released for the ZX Spectrum and the Spectrum Next, cassette recordings read into tape images, and character sets in Paint. Every new piece of text is in German, French, Italian and Spanish too.

**Making music**
- **Tracker** (File, New as, Music): Limoniter's own module editor in the look of the later ProTrackers, made for a large window: Amiga 4 and 8 tracks (`.mod`) and PC 8 or 16 tracks (FastTracker 2 `.xm`), with any `.mod`, `.xm`, `.s3m` or `.it` opening in it. Every track side by side with its scope and VU meter, the sample list and wave beside the pattern, piano keys, blocks, transpose, undo for everything, every change heard at once, and **Convert** between targets. Modules save back byte for byte.
- **Chip tracker** (`.lcs`): songs for the sound chips of nine machines (Spectrum 128, Amstrad CPC, MSX, Atari ST, Spectrum Next with its three AYs, Master System, Game Gear, BBC Micro and Atari 2600), with volume, arpeggio, pitch, mix, noise and wave tables, saved as WAV or VGM. An AY song is saved as a Spectrum 128 program by Limoniter's own Z80 player, which matches the tracker register for register.
- **Sound editor**: a sound's waveform down to single samples, selections that snap to zero crossings, cut, paste, mix, gain, normalise, fades and envelopes drawn as curves, **Correct to a key** (with Guess the key) and **Tune to a note**.
- **Sample library** (Tools, Music): instruments kept as ordinary WAV files in folders you can see and sync, with Limoniter's starter instruments, reached from the tracker and the sound editor.
- **MIDI files as modules**: a `.mid` opens and plays as a ProTracker or FastTracker module, its instruments from a SoundFont you choose or made by Limoniter.
- **Restore 8-bit samples**: an old module's or WAV's 8-bit samples made 16-bit, the steps smoothed without inventing anything, compared by ear and by eye.

**Playing and saving music**
- **Chip music played**: C64 SID tunes on Limoniter's own 6502, Atari ST and Amstrad YM files, VGM and VGZ logs, and Spectrum and CPC `.ay` files, in the preview, LimAmp and Audioscapes.
- **Save as audio** and **Convert to audio**: WAV, AIFF, IFF 8SVX, FLAC, MP3, Ogg Vorbis, Sun `.au`, VOC, AVR and raw samples, with machine presets (Amiga Paula rates, Atari ST, SoundBlaster, C64 and Spectrum digis), a good resampler, dither and Listen first. The MP3 and Vorbis encoders are Limoniter's own.
- **Raw sound in and out**, every depth and byte order, and **Open raw sound** with the wave drawn as you choose the layout.
- **Sound tags** shown and edited for MP3, FLAC, Ogg, WAV, AIFF and 8SVX, pictures included, rewriting only the tag.
- **Text spectrum**: green, orange and red rows of characters in the music preview, one column a voice for a module.

**LimAmp, Audioscapes and Spotify**
- **LimAmp** (Tools, LimAmp, or its button on the status bar): a music player in the style of Winamp 2, with the main window, playlist and a ten-band equaliser that really filters, shade modes, double size, docking at a side of the window, Winamp's keys and the media keys.
- **LimAmp skins**: LimAmp's own Light, Dark and Grey, and the Winamp 2 classic skins (`.wsz`) you already have, drawn pixel for pixel. **Get skins** searches the Winamp Skin Museum, and Paint edits skins and makes new ones.
- **Audioscapes**: music linked to a document theme, fading between themes. **One sound at once**: whatever you start, the newest sound wins and the Audioscape waits.
- **One file, one playback**: the same file open in LimAmp, the preview, the tracker and the sound editor is one playback that all of them follow.
- **Now playing**: another program's music (Spotify, a browser, a media player) in the status bar with its controls, giving way when Limoniter makes a sound.
- **Spotify** (Tools, Spotify): Limoniter as a remote control for Spotify through its Web API, with your own free Spotify app and the sign-in kept in the system's secret store.
- **Find modules online**: Modland's archive searched, a module heard first, opened in a tab or added to an Audioscape.

**The game kit**
- **Platform games** (File, New as, Games; `.lgame`): rooms of tiles, the player with moves from presets and every number editable, enemies, lifts, keys, doors and pickups, played at once with F5, recorded and replayed.
- **The rules language**: the game's rules written in words (`when touched if player is not invincible: lose a life`), checked as you type with problems in plain English and suggestions, coloured and completed, with **Why it happened** to step through each tick.
- **Released for the ZX Spectrum and the Spectrum Next**: F9 makes a 48K `.tap` and a Next `.nex` from generated Z80 source you keep, running the game's own rules through a small Z80 interpreter, tick for tick as Play does. The Next uses its tilemap and hardware sprites, and the music comes from the chip tracker.

**Retro**
- **Read a tape recording** (File, Open from audio): a cassette recording, from a sound file or live from a line input, read into a tape image for the Spectrum, CPC, ZX81, ZX80, C64, VIC-20, BBC Micro, Electron and MSX, every block checked and a bad one kept and marked.
- **Character sets in Paint** (File, New character set; `.lfont`, `.psf`, `.bdf`): a font as a sheet of glyphs painted with Paint's tools, keyed by character rather than position and compiled for each machine's codes.
- **Character and sprite editor**: Commodore 64 characters and sprites, hires and multicolour, beside the Spectrum's and the Next's.
- **Place a picture** in Paint, made into the page's colours and moved, scaled and turned as a new layer, and a **reference picture** to trace over.

**Languages**
- Every piece of text added since 0.19.0 is in German, French, Italian and Spanish.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

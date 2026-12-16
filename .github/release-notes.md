Limoniter 0.23.2 brings LimAmp's Auto DJ, which plays a playlist as one continuous mix, opens a project's terminals again with it, lets you select and copy in a terminal, and makes a question from an AI agent hard to miss.

**LimAmp**
- **Auto DJ** (the playlist window's MISC menu, **Auto DJ**): the playlist played as one continuous mix, in its own order. **Radio** trims the silence between songs and overlaps them briefly, **Smooth** crossfades from where a song starts fading out, and **Album** plays gapless, keeping an album's quiet songs quiet. **Level the loudness** (on at first) brings every song to the same loudness through a limiter that never clips, and **Keep songs whole** never cuts a song short. Each song is measured once in the background (its loudness, where its sound starts and ends, how it fades in and ends), and where the measuring isn't sure, Auto DJ does a clean fade. The choice is kept for each playlist, and LimAmp's title says when a change of song is coming.
- **Choosing a LimAmp skin works while a theme brings its own**: a document or window theme can bring a LimAmp skin, and while one did, a skin chosen from LimAmp's Skin menu (or a skin file, the museum or Paint) was hidden by the theme's and seemed to do nothing. The one chosen now shows at once, and that theme brings it from then on.

**Terminals**
- **Terminals open again with their project**: the terminals open in a project when it's closed (or when Limoniter quits) come back when it's opened again, each in its folder and with its name, as its files do. Nothing is run in them again; a terminal ticked **Keep with this project** still runs its start command. They're noted in your own project file, not in the folder that goes into Git, and the **Reopen** tick when closing a project covers them too.
- **Select and copy in a terminal**: drag across the text, double-click a word or triple-click a line. **Ctrl+C** copies what's selected, and with nothing selected interrupts the program as it should (before, Ctrl+C and Ctrl+X never reached the program at all). **Ctrl+Shift+C** and **Ctrl+Shift+V** copy and paste, and the terminal's right-click menu has **Copy** and **Paste**. On a Mac, Cmd+C copies and Ctrl+C interrupts.

**AI agents**
- **A question waiting for you stands out**: a question from Claude Code or Codex, a request to allow something, or a plan to agree to is tinted with the accent colour and edged with it until it's answered, pulses for its first few seconds, and the transcript scrolls to its top when it comes, so a long one is read from its start.
- **Signing in to Claude in WSL works**: the sign-in command was typed as PowerShell takes it, which bash refused ("syntax error near unexpected token `&'"). It's now typed as the shell it goes to takes it: bash in WSL or Git Bash, PowerShell or cmd.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

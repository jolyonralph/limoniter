Limoniter 0.22.1 fixes four things found in 0.22.0: a New session box that could stop the window in a project inside WSL, the AI agent being sent the file in front with every message, Preview in Open a module from Modland, and a read-only box when editing an MP3's tags.

**Fixes**
- **New session in a project inside WSL** no longer stops the window. A project in WSL, saved and opened again, came back with its folder in a mix of both slashes, so Git ran from Windows across the share instead of inside WSL, and the New session box waited for it. Git runs inside WSL for such projects again, and the box asks it on a thread of its own, as does the session bar's Ask the other to review.
- **The AI agent is told which file is open, not what's in it.** Each message names the file in front, and the agent reads that file, or any other, itself when it needs to. What's selected in it and the language servers' problems go with one message from the **+** in the row above the box, or with every message with Settings, Send what the editor shows with each AI agent prompt, which is now off for everyone.
- **Preview in File, Open a module from Modland** plays: it stopped as soon as it started.
- **Editing an MP3's tags** (or another sound file's) no longer brings up the read-only box after Enter or a click beside a tag. The tags are written into the file properly; its bytes stay read-only by hand, and they take the keys only when clicked.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

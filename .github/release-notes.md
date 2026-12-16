Limoniter 0.23.3 mends the AI agents panel, where the end of every line could be cut off, and where many subagents pushed the box you type in out of sight, and adds Send now for a message waiting to be sent.

**AI agents**
- **Nothing in the transcript is wider than the panel any more**: a long command the agent ran (its line in the transcript can't wrap) made the transcript, and the box you type in, wider than the panel, so the end of every line after it was cut off, the more so the narrower the panel. A command's line is now cut to fit with an ellipsis, with all of it when you point at it; pictures are kept to the panel's width; each part of the transcript keeps to the panel's width whatever is in the part before it; and the box you type in can't be widened by the transcript at all.
- **A long list of subagents no longer pushes the box you type in off the panel**: the list of subagents and tasks above the transcript grew with every subagent, pushing the transcript and the box you type in below the bottom of the panel. It now keeps to a strip of its own (at most a quarter of the panel) that scrolls, with the running ones first.
- **Send now** beside a message waiting to be sent: it stops what the agent is doing and sends that message at once (the others still wait their turn after it), as Stop and then Send would.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

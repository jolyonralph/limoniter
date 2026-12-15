Limoniter 0.23.1 gives AI agents environment variables of their own (a token or a password, kept out of the project's files), sends the agent less with each message, and lets you rename a terminal on its tab, kept with the project.

**AI agents**
- **Environment variables for AI agents**: names and values (a token, a password, a proxy) given to Claude Code and Codex when a session starts, for each account (**Environment…** in the account menu, the usual account too) and for each project (Project settings, General, **Environment for AI agents**). The project's wins over the account's for the same name. A **Secret** one shows as dots, with an eye to look, and is ticked already for names with TOKEN, KEY, SECRET or PASSWORD in them. They're kept in a file beside Limoniter's settings that only you can read, never in the project's files (which go into Git), the transcript or the logs, and a session in WSL gets them through `WSLENV`, never on a command line. The agent can read them, so tell it a variable's name rather than its value.
- **Less sent with each message**: the file in front is named once rather than with every message while it stays in front, and with Settings, Send what the editor shows with each AI agent prompt, the selection and its problems go again only when they change; the row above the box says what the agent has already. After the conversation is condensed, they're sent again. Limoniter's team tools are offered to the agent only in a team, so other sessions start with fewer tools to read.

**Terminals**
- **Rename a terminal on its tab**: right-click a terminal's tab (or double-click it), choose **Rename…** and type the name on the tab itself. Enter or clicking away keeps it, Escape leaves it as it was, and an empty name goes back to the usual one. In a project, a renamed terminal is kept with the project and opens again with its name.
- Terminal settings says, under a kept terminal's environment, that it's written into the project's file, which goes into Git, so passwords and tokens don't belong there.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

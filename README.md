Limoniter is an open-source text editor inspired by editors such as UltraEdit and Notepad++ with a special emphasis on support for legacy and retro formats such as 8-bit and 16-bit system character sets.

It's also a full IDE: open a folder and you get an Explorer with Git's status, Go to file and Go to symbol, a Search
panel that shows each replacement before it's made, files side by side, terminals in tabs, language servers (offered,
and installed for you) with quick fixes and formatting, and debugging for Python, C, C++ and Rust. See
[what's new](https://limoniter.com/whats-new.html) and [everything it can do](https://limoniter.com/features.html).

## Installing

Download the Windows installer, the macOS app, or for Linux the AppImage or the .deb, from
[Releases](https://github.com/jolyonralph/limoniter/releases). The Windows and Mac downloads aren't signed yet, so
Windows' SmartScreen and macOS's Gatekeeper will ask before running them the first time.

On Linux, the AppImage runs on most distributions from 2022 on (glibc 2.35 or later): make it executable
(`chmod +x Limoniter-*.AppImage`) and run it. The .deb is for Debian 12, Ubuntu 22.04 and later, and the systems made
from them: `sudo apt install ./limoniter_*_amd64.deb`. Both are for 64-bit Intel and AMD computers. A Flatpak, built
from source, is being readied for Flathub (`packaging/flatpak`).
A Microsoft Store version (signed by the Store) and `winget install Limoniter` are on the way: see
`packaging/windows-store` and `packaging/winget`.

## Building

Limoniter is written in Rust. `cargo build --release` builds it on Windows, Linux and macOS.

- **Windows** is the main platform: everything works, including file types in Explorer, Windows' spell checker and printing through the Windows print dialog.
- **Linux** builds and runs, and passes the same tests. Spell checking uses hunspell or aspell if either is installed, printing goes to the default printer through CUPS (`lp`), and kept SFTP passwords go in the system keyring. Building needs a C compiler, `perl`, `make` and ALSA's headers (`libasound2-dev` on Debian and Ubuntu, `alsa-lib-devel` on Fedora) for the built-in Spectrum's sound. OpenSSL is built in. `packaging/linux` makes the AppImage and the .deb (`make-appimage.sh`, `make-deb.sh`), and has the desktop entry, icons and file types they install.
- **macOS** builds and passes all the tests (they run on GitHub's Macs for every change), and each release has a macOS app to download (`packaging/macos/make-app.sh`). It uses Finder, the keychain, hunspell or aspell, and CUPS in the same way.

Offering Limoniter as the editor for chosen file types is only done on Windows so far.

## Code signing policy

Windows releases are to be signed through [SignPath Foundation](https://signpath.org)'s free code signing for
open-source projects: free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org). Until that's in place, releases aren't signed.

- **What's signed:** only the Windows installer and program built from this repository by its release workflow on
  GitHub's own computers, from a tagged version. Nothing built elsewhere is signed.
- **Who:** the author and maintainer, [jolyonralph](https://github.com/jolyonralph), writes and reviews every change and
  approves each signing request. There are no other committers.
- **Privacy:** Limoniter sends nothing anywhere unless you ask it to: it connects only to servers and devices you
  choose (SFTP, FTP, Send to device), and the coding assistant hands your code to Claude Code or Codex only when you
  use it. Choosing a language other than English fetches that language's file from limoniter.com. It collects no usage
  data.

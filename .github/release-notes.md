Limoniter 0.22.0 is the working-together release: teams, so people on the same repository in different places see each other's work, message, send files and give each other's AI agents tasks, through Git or the team's own relay; several projects in one window with a project bar; F9 building and running Rust projects; the agent panel's MCP servers and accounts; every key changeable, with a Vim keymap; tidier menus; Edit with Limoniter for mindat.org; GeoJSON maps of the Moon and the poles; Compile manuscript; screenplay revisions; and a Decade slider that turns the music preview's display from 1970s VU meters to a 2020s ribbon.

**Working together**
- **Teams** (Tools, Team): people working on the same repository from different places see who's online, which files each has **flagged** (a flag, not a lock), and where their uncommitted lines overlap. **Messages** with links into the code, **files and patches** sent to each other, **tasks for each other's AI agents** (only if the other person allows it), and a **shared memory** in `.limoniter/memory/` that Claude Code and Codex read. It all travels through Git, in each member's own hidden ref, signed and encrypted with keys no server ever sees.
- **The team's own relay**: `limoniter-relay`, installed on a Linux server with one command (`curl -fsSL https://limoniter.com/relay/install.sh | sudo sh`), which prints each person's pass; or as a container, or from Team, Host the relay here. Members also link **directly** when their routers allow, files up to 50 MB go straight across, and a summary says what happened while you were away.
- **Several projects in one window**: a **project bar** above the tabs, where each project keeps its own tabs, Explorer, Git, tasks, terminals, agent sessions and team; the ones behind keep running. All shows every tab with colour stripes; Ctrl+Alt+O switches.

**Coding**
- **F9 on a Rust project** builds it in release and starts its program. Limoniter built from its own source opens in a window of its own with its own settings, and a copy still running is moved aside for the build.
- **Agent panel**: MCP servers added, removed and signed in to from the panel, through each program's own command; Claude Code and Codex **accounts as named profiles**, chosen for each session; pictures an agent makes shown as thumbnails and opened as tabs.
- **Every key changeable**: two-key chords, Limonite Paint's and the debugger's keys in the Keyboard shortcuts box, and a **Vim keymap** (modes, motions, operators and text objects, counts, registers, `.`, search and `:` commands), also offered in Coming from. The Sublime Text and IntelliJ presets were checked against their own key files.
- **Find across lines**: a Find box of several lines, and Replace across lines in files of any size.
- **Developer tools**: XML to and from JSON, YAML and TOML with one stated convention; the JSON manager sharing the preview's editable tree, and YAML and TOML trees edited without losing comments or layout; JWT signatures beyond HMAC (RS, PS, ES256, ES384, ES512 and EdDSA, from a PEM key, certificate, JWK or JWKS); cron's `L`, `W` and `#`; QR codes in numeric and alphanumeric modes; lossy **WebP** saving in Limoniter's own Rust.
- **Menus tidied**: each menu now answers one question, and the specialised things are in sub-menus. File has Open recent, Open remote, Open retro and Open a link, Save elsewhere, and every export in File, Export; Run on machine and Send to device are in Retro, with a new Retro, Set up; Go to file is in Search; View has Show as, Tabs, Bars and Writing; Code has Languages and Developer tools; Tools is in groups. Your toolbar buttons, your own keys and a Custom profile follow their commands to their new places, and F1 still finds a command by its old name.
- On Windows the Open folder box lists WSL's Linux distributions.

**Maps and mindat.org**
- **GeoJSON maps of the Moon and the poles**, each in its own projection (the Moon, and the Arctic and Antarctic polar maps); rotate, extend and split shapes, and give points their altitude; `//` comments kept; FlatGeobuf, GTFS and GeoTIFF imported; Ctrl+V pastes onto the map.
- **mindat.org**: localities searched on the map and opened or added, and **Edit with Limoniter**: a locality's outline sent from mindat.org to Limoniter, edited on the map with its parent's outline for reference, and sent back.

**Writing**
- **Compile manuscript**: a book's chapters, in the outline's order, as **DOCX**, **EPUB 3** or **PDF**, in standard manuscript format or as a book to read.
- **Screenplays**: revision pages and colours (Final Draft's too), locked scene and page numbers with A-pages and OMITTED, page ranges for printing and PDF, bold, italic and underline when printing on Windows, copying from the page view, and the Scenes list for one character.
- The name maker has first names from England and Wales, France, Ireland and Norway.

**Music, pictures and files**
- **Decade slider** in the music preview: six looks for its display, from 1970s VU meters and a tape counter that turns, through the 1980s' text (the default, now with its own text buttons and colour, green or amber screens) and a 1990s Winamp analyser, to a 2000s car stereo, a 2010s pocket player and a 2020s spatial ribbon that answers the mouse.
- **Tab icons** tell a sound or module file from its editor: the cover's thumbnail for a sound file, a waveform for the sound editor, the tracker's own icon.
- **Preview** in the Modland box: a track is heard before it's opened, and opening it then doesn't download it again.
- **Read-only for packed files**: sound, pictures, video, archives, documents and fonts open read-only in hex, as a byte changed by hand would most likely break them. Typing offers **Allow editing**; Settings, Hex mode turns it off.
- **Picture details**: Nikon's and Sony's scrambled maker notes decoded (checked on real Nikon files), BigTIFF read, and C2PA signatures and certificate chains checked.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

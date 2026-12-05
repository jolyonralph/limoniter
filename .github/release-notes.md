Limoniter 0.20.0 is the modern coders' release: an agent panel you can build Limoniter in, source control for large repositories with changelists and line-by-line staging, multiple carets, find across lines, screenplays and novels, web and data tools with a gradient maker, GeoJSON maps edited as geojson.io does, every picture's metadata with AI badges, File properties that know each kind of file, your own keys with keymap presets, Coming from VS Code, UltraEdit or a JetBrains IDE, and profiles for retro coders, modern coders and writers.

**Getting started**
- **Profiles**: Retro, Modern, Writer or All (the default, as before) decide which menus, ribbon groups, New as sections and start page sections show; Customise shows or hides each one, and a project can name its own. Nothing is taken away: the command box and keys reach everything.
- **Coming from…** (the first run's welcome, and Settings, Import) finds VS Code's, UltraEdit's or a JetBrains IDE's settings on this computer and brings across what you tick: settings, keys, themes, snippets, grammars, recent folders and more. Your settings are saved to a file first.
- **Your own keys**: a Keyboard shortcuts editor in Settings (search, press a key to find what has it, record, reset, clashes shown first) and keymap presets for UltraEdit, Notepad++, Sublime Text and JetBrains. F9 stays Run in every one.
- **New as** has new sections: **Web** (HTML, CSS, JavaScript, TypeScript), **Data** (JSON, GeoJSON, CSV, SQL, YAML, TOML, XML) and **Creative writing** (a manuscript, a screenplay, song lyrics).

**The agent panel**
- **Build in Limoniter with Claude Code or Codex**: Auto permission mode, a turn the agent starts by itself shown as working, and the editor's file, selection and problems sent with each prompt; pictures pasted or dropped into a prompt; a `/` list of commands and skills.
- **Questions with choices** come as a form in the transcript; **edit the plan** before Start on this plan.
- **Checkpoints and rewind**: the files and the conversation taken back to any turn.
- **MCP servers** listed, switched and reconnected; **sign in and out** from the panel; **usage** with the cost at API prices and a graph of the week.

**Source control**
- **Large repositories**: Sync, a fetch in the background, ↓behind ↑ahead in the status bar, status read again on save, and line endings kept as Git keeps them.
- **Stage the selected lines**, or undo the changes on them, from the right-click menu and the diffs to stage from (Changes and Staged), as VS Code does.
- **Changelists**, as JetBrains' editors have them: named lists of uncommitted work, files and stretches of lines, each committed on its own (what else is staged stays staged).
- **Folder comparisons that ask Git first**, and Ignore line-ending differences as one switch.

**Editing**
- **Multiple carets**: Ctrl+D (Ctrl+K Ctrl+D to skip), Ctrl+Shift+L, Ctrl+Alt+Up and Down, Alt+click, with Enter and word moves at every cursor.
- **Find and replace across lines** with `^p`, `\n` or a pasted new line, in Find, Replace and Find in files.
- **Huge files without exceptions**: Trim, Sort, Remove duplicates, changing case, Fingerprint and Word Count go through multi-gigabyte files in the background.
- **Go to definition, Peek, Find all uses and Rename** on the right-click menu; **Find usages of a file or folder** across a project, resolved as each language's tools would.
- Shortcut clashes settled VS Code's way (Ctrl+Shift+P, Ctrl+H, F2, F5, Ctrl+P and the rest); F9 stays Run.
- **Mindat Markup** (`.mindatml`) coloured, its prose spell-checked.

**Writing**
- **Screenplays** in Fountain: coloured, Tab and Enter moving between elements, a scene navigator with each scene's page and length, and the pages beside the text in industry-standard layout, printed or saved as PDF with scene bookmarks; Final Draft (`.fdx`) read and written.
- **Manuscripts**: a novel as a folder of Markdown chapters, with the Manuscript panel's scenes, corkboard (Ctrl+K B) and outline (Ctrl+K L), characters, places and word-count goals.
- **Distraction-free writing** (Ctrl+K Z) with focus dimming and typewriter scrolling; **Readability** scores and hardest sentences; a **Name maker** for characters.

**Tools for the web and data**
- **Gradient maker**: stops, midpoints and easing mixed in RGB, linear light, OKLab, OKLCH or HSL; out as CSS, SVG, Tailwind, a colour scale or GIMP; as a machine's palette range; or a colour a line for the Amiga, C64, Atari ST, SNES, Mega Drive, Atari 8-bit, VGA and Spectrum Next, with a program to try it.
- **Web tools**: a Shadow builder, an Easing curve builder, CSS units and Palette from a colour; the regex tester says a pattern in words.
- **Developer tools**: JSON, YAML and TOML converted into one another; JWTs read, UUIDs, hashes, Unix times and cron in words; Tidy SVG; pictures resized and converted (to AVIF too); a QR code maker; a .gitignore and a licence added; HTTP status and MIME references.
- **JSON as a tree** in the preview: click a value to edit it, add, move, delete or change type, every edit the smallest change to the text, with Undo; YAML and TOML shown read-only.

**Maps**
- **GeoJSON** (`.geojson`, or JSON that is GeoJSON) shows as a map, with coastlines and borders offline and its Tree and Table beside it.
- **Edited on the map** as geojson.io does: draw, drag and add points, holes, a feature editor, the feature table, union, intersection, difference, buffer and more, a ruler, Lock and Clear all; every change a small edit to the text.
- **Import and export** KML, KMZ, GPX, TCX, CSV, XLSX, WKT, TopoJSON, polylines, OSM and Shapefiles, and photos' locations.
- **Online map layers and place search**, off until you turn on Online map services: OpenStreetMap, Esri, OpenTopoMap, Macrostrat geology, mindat.org's layers and more, with Nominatim search.

**Files**
- **Picture details** under the preview and in File properties: the format's whole structure, colour depth, bit planes and palette, and every piece of metadata (EXIF, maker notes, IPTC, XMP, ICC, Photoshop, C2PA) in tables to sort and search. **AI Generated** and **AI Edited** badges when the metadata says so.
- **File properties for every kind**: sound files (every tag and cover picture), music modules, SID and ST tunes, animations, disk images and archives (the whole contents as a table).
- **Windows**: choosing a folder on a OneDrive Desktop no longer says "No object for moniker".

New features show in English in the other languages until 0.21.0.

## Downloads

- **Windows:** `Limoniter-Setup-….exe`. This release isn't signed yet, so Windows may say it protected your PC: choose **More info**, then **Run anyway**.
- **Windows, portable:** `Limoniter-…-Windows-portable.zip`, with no installer and no administrator needed: unzip it anywhere (a USB stick, say) and run `limoniter.exe`. It keeps its settings and everything else in the `Limoniter data` folder beside it, leaving nothing on the PC, so several versions can sit side by side. It's unsigned too, so Windows warns about it as it does about the installer.
- **macOS:** `Limoniter-…-macOS.zip`. For Apple Silicon and Intel Macs. Unzip it and move Limoniter to Applications. It isn't signed by Apple, so the first time, open it, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 and earlier, Control-click it and choose **Open**).
- **Linux:** `Limoniter-…-x86_64.AppImage` runs on most distributions from 2022 on: make it executable (`chmod +x`) and run it. Or `limoniter_…_amd64.deb` for Debian 12, Ubuntu 22.04 and later: `sudo apt install ./limoniter_…_amd64.deb`. Both are for 64-bit Intel and AMD computers.

`SHA256SUMS.txt` lists each download's SHA-256, and `SHA256SUMS.txt.minisig` is its signature, which Limoniter checks before it updates itself.

See [what Limoniter can do](https://limoniter.com/features.html), [the file formats it knows](https://limoniter.com/formats.html) and [how it compares](https://limoniter.com/compare.html).

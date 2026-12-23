# tsinject26: Tree-sitter injections, HTML and CSS (0.26)

Grammars: tree-sitter-html v0.23.2 (5a5ca85) and tree-sitter-css v0.25.0 (dda5cfc), both MIT (notices added to
data/treesitter/LICENSES.txt); tables converted with tools/treesitter_convert.py, scanners ported by hand
(`src/treesitter/scanners/html.rs`, `css.rs`). Corpus: html 20/20, css 40/40 (all other grammars unchanged and still
passing: json 6, rust 151, c 85, cpp 105, python 117, javascript 116, typescript 112, go 67, java 108, bash 100, php 161).
`.html`/`.htm` (syntect "HTML") and `.css` ("CSS") now use Tree-sitter.

Injections: `src/treesitter/injection.rs`. Instead of porting the C "included ranges", each injected stretch's text is
joined and parsed whole, and node positions are mapped back through the list of ranges (the same tokens come out, as
the C lexer also reads straight across range gaps). `injection.combined` joins a pattern's matches into one layer (PHP's
`text` to one HTML page); `injection.include-children` honoured (otherwise children are cut out, as the C highlighter
does); `injection.language` from `#set!` or a captured node (PHP heredoc `<<<HTML`); nesting to depth 4, at most 1000
layers. Each layer keeps its tree and is reparsed incrementally (old joined text diffed against the new). Queries
shipped: php (injections.scm + injections-text.scm), html, javascript (tagged `html`/`css` templates; regex/jsdoc have no
grammar here so are skipped). Rust's and C++'s macro self-injections are not shipped. In ts_editor.rs, layers are parsed
with the document (on the thread too) and painted over the host's colours, deepest last; folds and Expand selection
still use the host tree only. `Query::has_property` added for value-less `#set!`.

Speed (test a_ten_thousand_line_file_parses_and_reparses_quickly, this PC with other builds running): before, a
one-character edit (which makes a syntax error) 5.0 to 8.2 ms and the tree 27,053 KB; after, 3.3 ms and 17,059 KB; an
edit that keeps the code correct 3.8 ms. Win: identical plain leaves are shared within a parse (a HashMap in Parser,
up to 65,536 entries), as C keeps small leaves inline; `memory_size` now counts a shared subtree once. Profiling showed the
rest spread evenly (reuse, reduce, shift, balance about 1 ms each); no big single cost left.

Semantic theme (asked mid-task): `capture_colours` takes `vsix::semantic_rules(scheme)` and, through
`semantic_theme::capture_as_token`, gives a capture the theme's semantic colour when a rule names it; else the scope as before.
Removed the `#[allow(dead_code)]` on capture_as_token.

Tests: corpora; `a_php_file_colours_its_html_and_the_script_and_style_inside` (PHP page coloured as HTML, its script as
JavaScript and style as CSS, the PHP still PHP); `an_edit_inside_a_script_is_reparsed_and_coloured_as_a_fresh_parse`;
`php_text_is_one_html_layer_across_the_php_blocks`; `a_themes_semantic_colours_go_to_the_captures_they_name`.
Screenshot of a PHP page looked right. Clippy clean on Linux and Windows; Windows tests (treesitter ts_editor semantic) 48 passed. Not tested: typing by hand in the window; macOS; the full suite (left to the merge).

FEATURES (Tree-sitter entry updated in place), WHATS-NEW and release-notes bullet added, IDEAS Done row added.
Shared files: none beyond ts_editor.rs, src/treesitter/, data/treesitter, semantic_theme.rs (one attribute line).
# pcboard26: the PC's board and first cards (0.26)

All in `src/pc/` (declared in `src/pc.rs` after pccpu26's `bus`): `pit.rs`, `pic.rs`, `dma.rs`, `ppi.rs`,
`keyboard.rs`, `speaker.rs`, `fdc.rs`, `hdc.rs`, `crtc.rs` (the MC6845, shared by CGA and MDA), `cga.rs`,
`mda.rs` (MDA and Hercules), `font.rs` (CP437 fonts). Nothing is in a menu yet: the machine (`machine.rs`, BIOS,
F9, panel) is the next agent's. No shared editor files touched; `src/pc.rs` gains a block of `pub mod` lines.

## How the machine wires them (for the machine agent)
- Clocks: crystal 14.31818 MHz = "dots". CPU clock = dot/3, PIT clock = dot/12 (one `Pit::tick` per 4 CPU clocks).
  `Cga::run_to(dot)` takes dots; MDA/Hercules have their own 16.257 MHz dots (`mda::dot_for_cpu_clock`).
  FDC and HDC move on in microseconds (`advance(us)`); the keyboard too (`Keyboard::update(&mut ppi, us)`).
- Speaker: after each PIT tick, `speaker.tick(pit.out(2), ppi.speaker_data())`; `pit.set_gate(2, ppi.timer2_gate())`
  when port 61h is written. `speaker.take()` gives mono f32 at the host rate (band-limited, AC-coupled).
- Refresh: `Refresh::update(&mut dma, pit.out(1))` each PIT tick; when `dma.pending()`, `dma.transfer(ch)` and hold
  the CPU for the cycle (`dma.stolen` counts them). Channel 2 = `fdc.dreq()/dma_read()/dma_write()/terminal_count()`,
  channel 3 = `hdc.dreq()/dma_read()/dma_write()`.
- IRQs into `pic.set_irq`: 0 = `pit.out(0)`, 1 = `ppi.irq1()`, 5 = `hdc.irq()`, 6 = `fdc.irq()`. INTR = `pic.intr()`,
  the second acknowledge cycle answers `pic.acknowledge()`.
- CGA memory: `cpu_read/cpu_write(offset, dot)` return the wait states (CPU clocks) to put in the bus Answer.
  Pass the dot of the cycle's T3 (`(clock + 2) * 3`); snow and waits both come from that.
- Ports: PIT 40-43h, PIC 20-21h, DMA 00-0Fh and pages 80-83h, PPI 60-63h, FDC 3F2/3F4/3F5 (+3F7 if
  `has_rate_register`), HDC 320-323h, CGA 3D0-3DFh, MDA/Hercules 3B0-3BFh.
- Hard disk protocol for our own BIOS: see the module comment in `hdc.rs` (select, 6-byte DCB, data by DMA or PIO,
  status byte, Request Sense). Sectors in the DCB count from 0.
- Fonts: `font::cga_from_rom` / `mda_from_rom` take IBM's 8K character ROM (or a 2K/4K dump); otherwise
  `own_cga(true)` / `own_mda()`.

## Entries
- FEATURES.md (when the machine can be used; nothing to see yet): "The PC's board in Limoniter's own code: the
  8253 timer, 8259 interrupts, 8237 DMA with memory refresh, the 8255 and the XT keyboard, the speaker (band-limited),
  the µPD765 floppy controller with 160K to 1.44M images and real seek and rotation timing, the XT's hard disk adapter
  with raw images of any shape, CGA cycle by cycle (snow, wait states, composite colour from old and new cards),
  MDA and Hercules. The person's character ROM if they have one, else Limoniter's own CP437 fonts."
- IDEAS Done row: `| The PC's board and first cards: PIT, PIC, DMA, PPI, keyboard, speaker, floppy and hard disk
  controllers, CGA (cycle-exact, composite), MDA and Hercules | 0.26 |`
- I left FEATURES.md, WHATS-NEW.md and release-notes alone: none of it can be seen until the machine exists.

## Tested (unit tests, `cargo test -- pc::`)
- PIT: each mode's output clock by clock against the data sheet (mode 0 N+1, first-byte stop, mode 2 low clock,
  mode 3 even and odd, mode 4 strobe, mode 1 one-shot, gate), latches, BCD, 8254 read-back and the 8253 ignoring
  it, new count waiting for period end, 18.2 Hz tick.
- PIC: BIOS init, priorities and nesting, non-specific/specific EOI, edge vs level, mask, spurious IR7, OCW3
  reads, auto-EOI, rotation, poll, set priority, special mask.
- DMA: a BIOS-style floppy read set-up, TC and status, masks/priority, auto-init, master clear, refresh from PIT
  counter 1 (100 refreshes in 1800 PIT clocks).
- PPI and keyboard: PC and XT switch reading, port B bits, the 20 ms clock-low reset giving AAh, byte timing, the
  shift register holding the next byte, overflow FFh, the set-1 table.
- Speaker: a 1 kHz tone's frequency and level; ultrasonic tone stays quiet (band limit).
- FDC: reset polling, specify, seek time (5 steps at 4 ms), read by DMA with TC result, multi-track, end of
  cylinder, rotation (same sector again waits a turn; the next one doesn't), missing sector after two index holes,
  wrong cylinder, overrun, write, format, write protect, recalibrate's 77-step limit, Read ID, invalid commands,
  motor off waits for ever, non-DMA read, data rate vs 1.44M media, disk change line, all seven image sizes.
- HDC: initialise, multi-sector read wrapping heads and cylinders, write, errors and sense bytes, interleave timing
  (3:1 about three turns a track, 1:1 a turn a sector), format, sector buffer, geometry guesses (MBR and size).
- CRTC: frame timing (114x262, 80x200 shown), addresses per row, start address, a total written below the count
  running round to 255, 16-line vsync, cursor blink.
- CGA: reenigne's wait-state distribution (one 3, three each of 4 to 8, average 5.8125), an 80x25 frame's dots and
  a character's pixels against the font from a synthetic memory image, 320x200 palette 1 bright with background
  and border, 640x200 colour, status bits, snow in 80 columns only, composite artifact colours steady and
  distinct, grey without colour burst.
- MDA/Hercules: 50 Hz frame, reverse, underline line, bright, invisible, ninth column joining box lines; Hercules
  configuration switch gating graphics and page 1, page 1 second bank, frame size, status bit 7 in vsync.

## Not tested / approximate
- Nothing has run real software yet: there's no machine. No real disks, no BIOS, no hardware comparison.
- Composite colour is a model (chroma phases in eighths, levels guessed), not reenigne's measured values; the
  web pages with those weren't reachable. It needs checking against 8088 MPH screenshots once the machine runs.
- Snow puts the CPU's byte in the one character fetched at that moment; real snow's exact cell/phase isn't modelled.
- The HDC's timings (seek 3 ms + 0.3 ms a cylinder, 100 µs overhead) are rough; Format Drive fills with zeros.
- FDC: scan commands answered as invalid; deleted data marks can't exist in raw images; no double-stepping.
- MDA font: our own 9x14 is the 8x8 letters drawn taller (box drawing and shades are drawn at full size); the
  person's ROM looks right. CGA thick font is the thin one doubled sideways.
- The 5150's PB2 switch-half choice follows the Technical Reference as I read it; checked only against itself.

# editor26: inlay hints, semantic colouring, sticky headers, the map
# ts26: Tree-sitter in safe Rust

Runtime: `src/treesitter/` (port of tree-sitter v0.27.3 `lib/src`, a1e07467; MIT, Max Brunsfeld): `lexer.rs`,
`subtree.rs` (Arc subtrees, all C "inline" leaves made heap ones), `stack.rs` (arena of nodes with manual reference
counts), `parser.rs` (parser.c nearly line for line), `node.rs` (Tree, Node), `language.rs` (tables), `query.rs` (a
backtracking matcher of my own, not a port of query.c: fields, `!field`, alternatives (with fields), groups, `? * +`
(greedy), anchors, `#eq? #match? #any-of?` with `not-`/`any-`, `#set!`; unknown node names make a pattern never match).
Left out: wasm, included ranges, cancellation, logging, changed ranges. Converter `tools/treesitter_convert.py`
(run with `python3 -I tools/treesitter_convert.py SRC/parser.c data/treesitter/NAME.bin`) turns parser.c into
zlib-compressed tables; lex functions become per-state character-range tables. Scanners ported by hand in
`src/treesitter/scanners/` (Rust, C++, Python, JavaScript, TypeScript/TSX shared, Bash, PHP). Notices in
`data/treesitter/LICENSES.txt`. Queries (highlights, tags) in `data/treesitter/queries/`, joined per language as each
grammar's tree-sitter.json lists them (C++ takes C's, TypeScript and TSX take JavaScript's).

Sources (tags and commits): json v0.24.8 ee35a6eb, rust v0.24.2 77a37472, c v0.24.2 b780e47f, cpp v0.23.4 f41e1a04,
python v0.25.0 293fdc02, javascript v0.25.0 44c892e0, typescript v0.23.2 f975a621, go v0.25.0 1547678a, java
v0.23.5 94703d5a, bash v0.25.1 a06c2e44, php v0.25.2 c1e13490 (the `php` grammar only; `php_only` not shipped).

Corpus (each grammar's test/corpus, in `src/treesitter/testdata/`): json 6/6, rust 151/151, c 85/85, cpp 105/105,
python 117/117, javascript 116/116, typescript+tsx 112/112, go 67/67, java 108/108, bash 100/100, php 161/161 (2 more
are for php_only). Random edits reparsed incrementally equal fresh parses (Rust, Python, JavaScript, 150 each).

Speed (release, this PC while other builds ran; test `a_ten_thousand_line_file_parses_and_reparses_quickly`): a
10,024-line Rust file (244 KB) parses in about 100 ms; a one-character edit reparses in about 6 ms (the brief asked
under 5: a little over; the editor then reparses on a thread, so typing doesn't wait). Memory: the tree is about
27 MB for that file (every subtree a 136-byte heap record; C keeps leaves inline in 8 bytes, so it would be a few
times smaller); the editor also keeps one copy of the text. Not done: shrinking the subtree record.

Checks (22 Dec): Linux full tests 8888 passed, 0 failed; clippy -D warnings clean on Linux and Windows; Windows
tests (treesitter ts_editor highlight text_buffer views menus settings) 465 passed. Screenshots of a Rust and a PHP
file looked right. Not checked: macOS, typing by hand in the window (only tests drive edits), a C oracle (building
the C sources here was refused, so the corpus files are the only check).

Editor: `src/ts_editor.rs` (DocTree per document: incremental reparse by diffing old and new text; a parse that
took 6 ms or more makes the next one go to a thread, as does the first parse of a file over 64 KB; colours a 64-line chunk at a time from highlights.scm mapped to
syntect theme scopes; folds; expand/shrink; `definitions` from tags.scm). Shared files touched, each marked
"Tree-sitter (ts26)": `highlight.rs` (LineColours field, prepare(), list_functions/outline_functions),
`text_buffer.rs` (`tree_folds` field; fold_end/can_fold use it), `views.rs` (ViewOptions.tree_sitter, written last
in to_settings), `settings.rs` (one row), `app.rs` (Expand/ShrinkSelection commands, Shift+Alt+Right/Left only when
the document has a tree, set_enabled), `menus.rs` (Edit, Select entries), `main.rs` (two mods).

Decisions for the person: Shift+Alt+Right/Left go to Expand/Shrink selection (VS Code) only in Tree-sitter languages;
elsewhere they still start a column block. Uncaptured text is the theme's plain colour, not the grammar's. Syntect still
runs underneath for brackets, strings and comments (spell checking) and when switched off.

# repair25: Repair a copy of a damaged Amiga ADF

New modules: `src/inlay.rs` (hints, their columns and the room they take), `src/semantic.rs` (token legend, decoding,
delta, per-line spans), `src/sticky.rs` (scopes from symbols or indentation), `src/minimap.rs` (the map's cached texture
and marks), `src/lsp_view_host.rs` (child of `lsp_host.rs`: asking for what's on screen, taking the answers in, and
`ide_demo` for pictures). Shared files touched, each by a small marked hook:
- `lsp.rs`: client capabilities (semanticTokens, documentSymbol, refresh support), `Server::capability`, the old
  `inlay_hints` removed (now `inlay::parse`), the fake server answers hints with a tooltip, tokens (full, range, delta)
  and symbols.
- `lsp_host.rs`: `Pending::{Hints,Tokens,Symbols}`, the refresh handler, the call to `lsp_ask_for_the_view`, the child module.
- `code_intel.rs`: `lsp_hints` is now `Vec<inlay::Hint>`; new `lsp_tokens`, `lsp_scopes`, covers.
- `views.rs`: `ViewOptions.ide` (`Ide`: inlay_hints, semantic_colours, sticky_lines, minimap_width, saved in the same
  settings text), `ViewState.{sticky: Vec<usize>, hint_goto, minimap, sticky_pieces}`, `TextLayout.hints_on`; in
  `paint_text` the column mapping (`col_x` adds the room of hints before a column), the split of text pieces at hints,
  semantic overlay, strike/italic, hint patches; `to_position` and hover/Ctrl+click for hints; the sticky strips; the
  map's drawing in `document_map` (large-file mode keeps the old plain map).
- `app.rs`: step `ide-demo`; sticky lines set via `sticky_lines` (in `outline.rs`).
- `menus.rs`, `settings.rs`: View, Show, Inlay hints and Semantic colours; Settings rows Sticky lines, Document map width,
  Inlay hints, Semantic colours.
- `text_buffer.rs`: nothing but `next_visual` was already public.

Decisions: the existing "Document map" is the minimap (same switch, same menu label); hints are off for large-file mode (wrapped text: see wrapghost26); a hint is left out while its line differs from when it was placed,
and tokens are likewise kept by line with a fingerprint; a cursor at a type hint's column sits before it, at a parameter
name's column after it. Themes' own semantic colours: see semtheme26 below.

Built `src/legacy_docs/word_win.rs` (Kind::WordWin, "Word for Windows 1 and 2"), listed with the other old-document
readers (probe, ALL_KINDS, convert). High confidence for nFib 44/45, Medium for 33/35 (no real Word 1.x file seen).

Layout found, partly from the descriptions and partly from the one real Word 2.0 file (nFib 45):
- FIB: fcMin 0x18, fcMac 0x1C, ccpText/ccpFtn/ccpHdd 0x34/0x38/0x3C; (fc long, cb word) pairs: STSH 0x5E, plcffndRef
  0x64, plcffndTxt 0x6A (not used), bteChpx 0xA0, btePapx 0xA6, CLX 0x11E.
- CLX: 0x02, **2-byte** lcb, PLCF of pieces; each piece 8 bytes (flags 2, fc 4 file offset, prm 2); text is one byte
  per character, no compression bit. Only pieces give the text; FKP runs are in file offsets (fc), not CPs.
- bte PLCF: n+1 fcs and n 2-byte page numbers. FKP: 512 bytes, fcs, 1-byte word offsets, crun in byte 511.
  Character record: length in bytes, then a CHP prefix (bit 0 bold, 1 italic, 2 strike, 7 hidden of byte 0; byte 1
  bit 1 looked like "special" on picture marks). Paragraph record: length in WORDS, istd, 6-byte PHE, sprms (5 jc,
  24 in table, 25 row end), padded. Cells end with 0x07; the row-end paragraph is a lone 0x07 with sprm 25.
- Not decoded: underline (the real file had none; the CHP layout past byte 1 isn't confirmed), fonts, sizes, STSH names
  (headings assume styles 1 to 9 are heading 1 to 9), header/footer split, annotations, picture data (fcPic).

Tested: unit tests build a plain file and a fast-saved file whose two pieces are stored in reverse order with a
paragraph and a character run straddling them, a table, centring, heading, footnotes, fields, pictures; truncations
at every length and 1200 random corruptions never panic. The real file (ignored test, LIMONITER_WINWORD_SAMPLE) is read
whole. Not tested: any Word 1.x file, files with sections/footnote tables of real size, pictures.

## What Word 6 / 95 / 97 to 2003 would need
They start D0 CF 11 E0: OLE2 compound files. Needs (1) a compound-file reader (header, FAT/miniFAT chains, directory)
to pull out the "WordDocument" stream and "0Table"/"1Table" (97+); (2) a FIB with the 0x20-offset layout of Word 6
(nFib 101 to 104) or the variable FibRgW/FibRgLw/FibRgFcLcb of Word 97 (nFib 193+), with fWhichTblStm, fEncrypted
(RC4/XOR) and fComplex; (3) the CLX with 4-byte lcb, PCD entries whose fc has the fCompressed bit (compressed pieces are
1252 bytes at fc/2) and Prc modifiers; (4) FKP pages with 13-byte BX entries for paragraphs (Word 6/95: 1 byte offset plus
PHE) and 97's PAPX with cb in words; (5) the sprm tables, which are 1 byte in Word 6/95 and 2 bytes (with size classes
in the top 3 bits) in 97+; (6) the STSH with style names and the sprm-based style definitions for headings; (7) fields,
bookmarks, tables with sprmTDefTable, lists (PlfLst) and Unicode pieces; the fast-saved piece logic here carries over.

# bootblk25: Amiga boot block recognition

Modules: `src/amiga_bootblock_id.rs` (identify, brainfiles, the Settings choice), `amiga_bootblock_scan.rs` (folder
scan), `amiga_bootblock_get.rs` (download from Aminet, take the brainfile out of the LHA), `amiga_bootblock_host.rs`
(Scan box and Get box). `Volume::boot_block()` (AmigaFs) feeds the disk browser line; File properties has a "Boot block
is" row; Greaseweazle's `Guess.boot` is read from sectors 0 and 1 of the first track.

For the repair preview: `crate::amiga_bootblock_id::suggests_new_boot_block(&Identity) -> Option<bool>` (Some(true)
virus or damaged, Some(false) known harmless, None unknown), `identify(&[u8])`, `standard_boot_block(dos_type, root, new_style)`.

Formats read: (1) Safe Hex International's `Bootblock.brainfile` ("BBBF", v1.09, 207 entries, 4346 bytes). Worked out
from `Programmers/BootblockLibrary.doc`, the BBBF.h header and the library's own 68000 code: `BBBF`, u32 file total
(Limoniter doesn't check it: the library computes it with a multiply loop), u16 entry count, then entries of four
longword numbers (0 to 255), u32 total, name and NUL; a `$VER:` string last. A boot block matches an entry when the
four longwords of the 1024 bytes, added, equal the total. The library only checks blocks whose first three bytes are
"DOS"; names ending " anti" are anti-virus boot blocks (shown as Utility); every other hit is a virus. (2) Limoniter's
own text list: `hash16hex kind name` per line, hash = FNV-1a 64 of bytes 12..1024 (`code_hash`), kinds virus, loader,
intro or demo, utility, standard. Nothing writes it yet; it lets a person or script add loaders and intros.
Not read: VirusZ III's `VirusZ_III.Bootblocks` ("VZIIBOOT", the Virus Help Team's 1981 harmless boot blocks): its
format isn't documented anywhere found and its record layout and checksum could not be worked out in the time.

Licences. BBBF package (Aminet util/virus/BBBF109u.lha, Johan Eliasson, (c) Safe Hex International 1992 to 1994):
"freely distributable as long as all of its files are included in their original form without additions, deletions
or modifications", programs that use the library or brainfile may distribute them along, credit to SHI required, no
commercial program without SHI's permission, at most 6 dollars for distribution. So the brainfile is NOT bundled and
no part of it is in the tree or the tests: the person downloads it (Get it...), or chooses their own copy. The SHI
note warns to take the brainfile only from a trusted source. The download is pinned by size (18857) and SHA-1.
Virus Help Team's VirusZ_III.Bootblocks: its doc says "free for anyone to use"; not used, since unreadable.
The standard boot code is a few dozen bytes of system code given as data for recognition, as every virus checker did.

Tested: standard blocks in all DOS types, checksum, empty, non-DOS, hand-built BBBF and text brainfiles, 3000 rounds of
fuzzed brainfiles and boot blocks (never panic), the chosen brainfile, the LHA take-out with wrong size/hash/members,
the folder scan on temp ADFs (viruses first, Cancel), the Scan box and Get box in the app, a virus line in the disk
view, Identify. Not tested: any real virus or real brainfile in a test (none is in the tree); I did run the real
BBBF109u brainfile through the parser by hand (207 entries read, version 1.09). The header total isn't verified.
Decisions: Get it downloads from Aminet because the Virus Help Team site doesn't host the brainfile; DMS/ADZ disks are
scanned, but only plain ADFs open in the disk browser as AmigaDOS volumes with the line (ADZ and DMS unpack to ADFs
there too, so they get it as well). A boot block with a wrong checksum that a brainfile names is still called a virus.

# ghost26: inline AI completion (0.26)

New modules: `ghost.rs` (sources, requests, replies, cleaning, keys, usage, local-server finding; tests in `ghost_tests.rs`
with a fake HTTP server), `ghost_view.rs` (per-view state, debounce, thread, cache, keys, drawing; tests in
`ghost_view_tests.rs`), `ghost_next.rs` (next edit: diff, prompt, strict parse), `ghost_host.rs` (per-file rules,
Code menu switches, status-bar mark), `ghost_settings.rs` (Settings page).
Shared files touched (small hooks): `views.rs` (ViewState.ghost; `ghost_view::key` at the top of the event loop,
`typed` after it, `tick` after input, `paint`/`paint_next` at the end of text_pane), `app.rs` (`mod ghost_host`,
`ghost_prepare` before a view is drawn, `ghost_status` in the status bar), `menus.rs` (Flag::Ghost, three Check rows in
Code, Assistant), `settings.rs` (Special::AiCompletion row and heading), `main.rs` (mods).
Choices live in `ai-completion.txt` beside settings.txt (never a key); keys in the system keychain, service
"Limoniter AI completion", accounts `anthropic` and `openai`; today's tokens in `ai-completion-usage.txt`.
Anthropic request (checked with the claude-api skill): POST /v1/messages, x-api-key, anthropic-version 2023-06-01,
`claude-haiku-5-5`, thinking disabled, effort low, system prompt with <CURSOR> marker; no temperature or prefill (400 on 5.5).
A multi-line answer pushes the real lines below it down (ghostdown26): `views.rs` puts blank "filler" slots (`wrap::Slot::filler`,
a `sub` above 0 so no line number, fold mark or other gutter item) under the cursor's line, so everything below shifts;
a click on those rows lands at the end of the cursor's line. (Word wrap, filtered views and mid-line: see wrapghost26 below.) Tests: `ghost_view_tests` (rows move down and back after Tab/Esc, line numbers,
click). Not tested: a screenshot, sticky headers with a ghost showing.
Next edit goes by chat on every source (a small FIM-only local model may answer badly; its answer is strictly checked).
Not tested: real Ollama/LM Studio/llama.cpp, the real Anthropic API, the keychain, the look on screen.
Tested: unit tests in each module; egui tests (views::tests) for clicks skipping a hint, Ctrl+Alt, sticky click, the map
redrawn only on change, dragging in the map; lsp_host test with the fake server for hints, tokens (delta), symbols and
re-asking after an edit. Not tested: a real language server (none installed here: rust-analyzer's proxy has no
component); Mac; high-DPI textures.
Left: `/range` tokens aren't merged with a delta.

# textblock26: Edit as text (a stretch of a binary as a text tab)

Where: Edit, Edit as text... and Select text block; the hex view's right-click menu (Edit as text...); View, Show as, Hex. No key (none free that fits VS Code's way).

New modules: `src/text_block.rs` (finding the block, own-font-order guess, the rules learned from a block, encode and decode; tests in `text_block_tests.rs`) and `src/text_block_host.rs` (the box, the tab's bar, keeping the text to the rules, write-back, checksum fix; tests in `text_block_host_tests.rs`).

Shared files touched (small hooks): `app.rs` (Document field `block`, `Limoniter.block_ask`, Commands `EditAsText` and `SelectTextBlock`, `save`/`save_as` go to `block_save`, `block_bar` beside `narrow_bar`, `block_ask_box` in `dialogs`, word wrap forced for a block with no line breaks in `text_view_options`, block tabs left out of recovery copies), `menus.rs` (two Edit items, two Hex items, `can`), `views.rs` (a hex right-click item and `ContextCommand::EditAsText`), `main.rs` (`mod text_block`).

Choices: the block's rules are learned from its bytes (case, line breaks, own-font span, fill). An own font order is a constant offset (A=0, A=1, space=0, ASCII minus 32, any other), with the space byte named when the font puts it elsewhere. A zero or $FF ends text when found; a last character with the top bit set ends it too. A selection ending in a zero or $FF has that byte kept as the end marker. Fill with zeros is only offered where a zero byte isn't a letter of the font. The text is kept as Unicode in the tab, converted through the character set's table (a byte it can't show, or can't write back as itself, is a `{$XX}` token; a real `{` before `$` is one too). Writing back compares the block's bytes with what they were when read (not the version), so Undo in the binary is fine. Checksums: ROM headers (Mega Drive, Game Boy, SNES, Kickstart) and the Amiga boot block use the fixes that exist (`binary_tools`, `amiga_bootdisk`); nothing new built.

Tested: the unit and window tests above (zero, $FF and high-bit ends, own font orders, padding, too long, upper-casing, refused characters, line breaks with and without, tokens, write-back exact, one Undo, binary changed meanwhile, Select text block, boot-block checksum). Not tested: a real demo or disk, the look of the bar and box (no screenshot taken), ADF disk browser case (only the boot block is covered), multi-byte character sets (Latin-1 is used instead), keyboard/mouse editing through a real window (edits were driven through the text buffer).
# mapmodes26

Built: document map colourings (right-click the map, or Settings, Document map colours): Syntax colours (default), Plain, Newest. Kept as `minimap_mode` in the view settings.
Newest: this session's edit times (new `times` map in `LineStore`, moved with the `changes` map, so inserts/deletes shift them; undo/redo count as fresh edits), then `git blame --line-porcelain` run on a thread (when Newest is first shown, and after each save), lined up with the document by a short diff if line counts differ. Log-scaled heat, hover text in the map. No edits and no Git looks Plain. Disk-backed (64 MB+) files keep the old plain map.
Colour tags: own layer `minimap::paint_tags` drawn after the picture in every mode (and in the large-file map).
Shared files touched: line_store.rs (times), text_buffer.rs (change_times, saved_at, blame_target), views.rs (menu, Ide.map_mode, ContextCommand::MapMode), app.rs (handler, `map-mode:` screenshot step), settings.rs (row), git_host.rs (sets blame_target).
Tested: unit tests in minimap.rs, views.rs, text_buffer.rs; blame run against a real temp repository (not a fake git script: PATH changes would race other tests). Screenshots of Syntax and Newest looked at (Newest's warm colour changed afterwards, not re-photographed). Plain not photographed.
Not tested: macOS/BSD; very large files' blame time.

# wrapghost26: ghost text and inlay hints in every view

New in `wrap.rs`: `row_starts(line, width, shifts)`, `slots`, `step` and `sub_of` take the line's hints (`inlay::Shift`s, through a `ShiftsAt` closure); a hint is never split and its cells count towards the row's width. `Slot::row_shifts` gives the hints that belong to one row. `views.rs`: hints are drawn in wrapped text (per-row shifts in `paint_text`, `to_position`, hover spots, caret, `wrapped_key`), `inlay_hints_shown` lost its `wrapping` argument, `caret_spot` now includes hint cells (so completion and signature popups sit right), the horizontal reveal counts the caret's cells (hints before it) and the scroll range allows for the caret line's hints.
`ghost_view.rs`: `Ghost::layout` replaces `extra_rows`; the grey text is laid out as rows (`Layout`, `Row` with how many characters are grey), wrapped at the view's width with the same rule as real text (after spaces where it can), the first row continuing the cursor's row. In filtered views and with word wrap the rows are filler slots as before (no more covering the rows below). Mid-line: `Shown.tail` is what follows the cursor; the real rest of the line is covered on the cursor's row and drawn again (plain text colour, no syntax colours while the ghost shows) after the last grey line; with wrap this is only offered when the cursor is on its line's last row. `wanted_here` follows VS Code: closing brackets and quotes (`) ] } > " ' backtick ; ,`) and spaces only, or anything if `Config.mid_line_always` (saved as `mid_line_always`, Settings, AI completion). Typing what the suggestion says keeps it only if the tail is unchanged.
Tests: `wrap::tests` (hints and rows), `ghost_view_tests` (layout, mid-line rules, wrapped/filtered/mid-line windows), `views::tests` (wrapped rows with hints, clicking a hint on a later row, scrolling by cells). Not tested: a real model answering mid-line (the request already carried the text after the cursor); the look beyond the screenshots; a hint wider than a whole row; Mac.

# semtheme26: themes name their semantic colours; ranges merged with deltas

New `src/semantic_theme.rs` (Selector, Rule, SemanticRules, VS Code's fallback scope map, `capture_as_token` for
Tree-sitter). Hooks: `vsix_theme.rs` (ThemeFile.semantic and semantic_highlighting, read through `include`; Converted.semantic),
`vsix.rs` (LoadedTheme.semantic, `semantic_rules(scheme)`), `semantic.rs` (`look_of`/`look` replace `colour_of_kind`;
`Tokens` gains `complete`, `ranged_at`, `after_range`, `after_full`), `lsp_view_host.rs` (asks a range while the whole/delta
is pending, one set), `main.rs` (a mod). Bold and underline from a theme are read but not drawn (Span has no field; wrapghost26 owns drawing).
Tree-sitter: ts26 can call `semantic_theme::capture_as_token(name)` then `semantic::look(kind, mods)` to take a theme's colours; not wired.
Rules at the same score: the later one in the file wins. Languages after `:` in a selector are ignored. Only .vsix themes can carry rules
(Limoniter loads no other theme files; .tmTheme/Sublime colours reach names through the fallback scopes). No IDEAS row existed for this.

# pccpu26: the 8088 and 8086

- `src/pc/bus.rs` (committed first): the `Bus` trait the processor drives, a call per bus cycle (memory read and
  write, I/O read and write, the two interrupt-acknowledge cycles), each with its T1 clock, kind, width, S3/S4
  segment and LOCK, answered with data and wait states; `intr`, `nmi` (rising edge), `advance(clock)` to step the
  board's chips, `halt`, `next_event` (skip ahead while halted), `pause` (breakpoints). `FlatBus` for tests.
  The board is asked at T2 (data latched at T3/last Tw): a device sees a cycle up to two clocks before the chip's
  strobe. DMA refresh is the board's to count as wait states (MartyPC's own DMA model in the CPU is left out).
- `src/pc/cpu.rs` + `src/pc/cpu/`: a port of MartyPC's `cpu_808x` (commit 05c0d088, MIT, Daniel Balsom; notice
  kept in each file) to safe Rust and the `Bus` trait: generic `Cpu<B: Bus>`, `Model::I8088 | I8086`; `step()` runs
  an instruction then any interrupt (MartyPC's step + step_finish), `run(until_clock)`, `registers()`,
  `set_registers()`, `Registers::text()`/`flags_text()`, `queue_bytes()`, `recording`/`pins` (each clock's pins).
  Left out: MartyPC's debugger, validator, logging, call stack, V20/NEC and Harris parts. Decode table holds an `Mc`
  enum (generated) instead of method pointers. Three timing fixes over MartyPC from the tests: the interrupt
  routine's flags push and FARCALL's CS push start on their microcode line (1a5, 06d) rather than after it; TEST
  r/m,imm with a register operand spends its clock before the immediate.
- `src/pc/cpu_view.rs`: disassembly lines from CS:IP through iced-x86, with the 8088's own readings (POP CS,
  60-6F jumps, C0/C1/C8/C9 returns, SALC, F1 LOCK, SETMO/SETMOC).
- Tests: `pc::cpu::tests` (programs on FlatBus: loop, flags, divide error's pushed IP, INTR wakes HLT with two
  acknowledges, NMI edge, byte vs word fetches, REP MOVSB, the lost prefix, wait states), `pc::cpu_view::tests`.
  Ignored: `singlesteptests_8088` (LIMONITER_8088_TESTS=/root/lwt/pc-testdata/8088/v2), `singlesteptests_8086`
  (LIMONITER_8086_TESTS=/root/lwt/pc-testdata/8086/v1), LIMONITER_X86_ONLY=CD,F6.0 for some files,
  LIMONITER_X86_FULL=1 for whole clock listings; `speed`.
- Results: 8088 v2: 3,007,000/3,007,000 registers, flags (undefined ones too) and memory; 3,006,693 every clock
  (all failures C6 MOV r/m8,imm8: 307, where the real chip starts and aborts a delayed prefetch). 8086 v1:
  646,000/646,000 exact, 603,531 every clock (INT/INTO, divides' exceptions, and ALU writes after a delayed
  prefetch are a clock off; MartyPC's 8086 is newer than its 8088). The 8086 v2 set is MOO binary, not read.
  Speed: 5.3 MIPS in release, 15 times a real 4.77 MHz 8088 (one core, machine busy).
- Not tested: WAIT with a TEST pin (no 8087), LOCK against another bus master, the trap flag and INTR timing
  against hardware (the v2 8088 set doesn't exercise them; the 8086 v2 "tin" sets do but are MOO).
- Test sets: SingleStepTests 8088 and 8086, MIT; in /root/lwt/pc-testdata, not in the tree.
- FEATURES (Running programs), WHATS-NEW 0.26.0, release-notes, IDEAS Done row added.
# savedmach26: saved machines, hard disks, Drive A

**Built.** Retro, Machines (New machine…, Open, copy, rename or delete…). `src/machine_store.rs` (folder format, `Store`,
`Saved`, `Lock`), `src/hard_disk.rs` (PC raw/formatted images, Amiga .hdf, `BlockDisk`/`FileDisk`), `src/machine_choice.rs`
(F9's choice), `src/machine_launch.rs` (what a core is given), `src/machine_host.rs` (the boxes, Drive A's list).

**For the PC agents (src/pc/).** Read a machine with `machine_store::Store::standard()` (or `Store::at(path)` in tests),
`.get(name)` gives a `Saved`: `setting("model")` etc. (free `key: value` settings, written `setting.KEY` in `machine.txt`),
`disk_paths()` (C: first, at most two), `floppy_paths()`. Open a disk with `hard_disk::FileDisk::open(path, writable)`, which
implements `hard_disk::BlockDisk` (`sectors`, `read_sector`, `write_sector`, `geometry`; every PC image is 16 heads, 63
sectors). Take the machine's lock with `Lock::acquire(&saved)` and call `keep()` at least every few seconds (stale after 20 s).
Settings starting `option.` are passed to a libretro core as they are. Add disks with the helper in `machine_host::add_disk`
(private) or `hard_disk::make_pc` / `make_hdf`.

**Files.** `machines/NAME/machine.txt` (first line `limoniter-machine 1`; `kind`, `description`, `last-used`, `copied-to`,
`setting.*`, `floppy`, `disk`), the images beside it; `machines/always.txt` (project folder, kind, machine; empty = fresh).
Copy makes a second machine and sets `copied-to` on the original; Put back restores from that machine.

**Tested** (all pass on Linux): description round trip and a description can't name files outside its folder; new, copy, put
back, rename, delete; order last-used first; Always use this; the lock (second window refused, stale taken over, owner's drop
leaves the new lock, busy machine can't be copied/renamed/deleted); F9's choice; every PC size and DOS kind formatted, then
read back and written by Limoniter's FAT code (HELLO.COM and a folder), partition table checked, `fsck.fat -n` and `mdir`
agree when installed; blank image all zeros; the boot code assembles with Limoniter's x86 assembler; .hdf with an RDB
(checksums, geometry, DOS\1 partition, recognised by the disk reader) and plain; the playlist for a floppy plus disks; the
program is on the floppy and the hard disk file is byte-for-byte unchanged; Amiga model to `puae_model`; Drive A's list.

**Not tested (needs the real things).** No DOSBox Pure or PUAE core is installed here, so these are untested against the
cores: that DOSBox Pure mounts the playlist's floppy as A: and the image as C:, and boots/uses a hard disk from the list;
that PUAE takes an ADF plus an .hdf from one `.m3u`; that the RDB hdf is accepted and mountable by PUAE and formatted by the
Amiga; that the PC boot code boots (MBR + partition boot code) in DOSBox/QEMU and that DOS FDISK/FORMAT/SYS accept the
formatted images. Drive A while running needs a new helper command, `{"cmd":"swap_disk","index":0,"path":…}` (libretro's
disk control interface), which limoniter-retro doesn't have yet: its error ("isn't a command") makes Limoniter put the
floppy in as the program and start the machine again, hard disk kept. The helper is in `/mnt/h/Limoniter/limoniter-retro`.
Windows: see the report.

**Shared files touched (small hooks).** `src/main.rs` (4 `mod` lines), `src/app.rs` (`NewMachine`, `Machines`; `mod
machine_host`; `machine_dialogs` call), `src/menus.rs` (Retro > Machines, `can()`), `src/run_host.rs` (`Running.machines`),
`src/retro_host.rs` (`RetroRun::start_with`, `saved` fields, Drive A button, restart keeps the machine),
`src/media/write/mod.rs` (`fat_now`), `src/amiga_run.rs` (`amiga_name` is `pub(crate)`).

**Left.** Machine settings beyond the Amiga model (the PC's processor, memory, graphics, sound) wait for the PC's own
core; editing a machine's settings and floppies list in the box; more than the PC and Amiga kinds (ST, Mac, Archimedes);
FAT32 and disks over 504 MB formatted; a formatted Amiga FFS hdf.

**Disk sets (added 23 Dec).** `machine_launch::disk_set` finds a set from `Name (Disk 1 of 3).adf`, `Name-1`/`_2`/` 3`, letters
(`Name-A`, `Name (Disk B)`) or an `.m3u`, in order. The panel shows `Disk N ▸` and `Disks…` for a set picked through Drive A.
`prepare_set` copies up to four disks as a playlist with `puae_floppy_multidrive` and at least the chip memory asked (1 MB:
`puae_chipmem_size=2`); the PUAE option names and values are guesses from its menus, untried. NOT done: a helper change for
libretro's disk control interface (no hot swap; Limoniter restarts the machine with the disk instead); F9 itself doesn't start
a set (only `prepare_set` exists, not yet called from the UI); no ZIP-of-disks; no fake-core test of the disk-control calls.

# diskswap26: disk sets that really run, swapped through the helper

**Built.** `src/disk_sets.rs` (new): which machines take sets (Amiga, C64, ST, Spectrum, PC), finding a set from any disk,
an `.m3u` or a ZIP of disks (`find`, `zip_disks`, `first_disk`), and the running set's state (`Disks`, `Change`).
`machine_launch::prepare_set(kind, saved, model, set, first, folder)` now lays out every disk (copies, `set.m3u`, labels
`FILE|LABEL` for PUAE/VICE only), disk `first` at the top, saved hard disks after; gives `SetLaunch { launch, copies, order }`.
F9/Run on a disk of a set, an .m3u or a ZIP (run_host: `first_disk` hook) starts the whole set (`RetroRun::start_with`'s
new `set` argument, from `set_start_for`: only when the run is itself a disk image, so a program picked off a disk runs
alone as before). Panel: `Disk N ▸` and `Disks…` for any set run, through `pick_disk` (helper `insert_disk`), or a restart
with that disk first when the helper/core can't (`restart_first`). Drive A (saved machines) now adds the floppy and its
set via `add_disk`, `insert` on the chosen one; old helpers still restart with the floppy as program. `Ready.can_swap`,
`Ready.disk_control`, `Ready::swaps_disks`. `machine_host::Active` lost `pending`, `set`, `at`.

**Helper (limoniter-retro 0.1.4, /root/lwt/retro-helper26, committed there).** Env 13, 57 (answers 1), 58; commands
`disks`, `eject`, `disk_index`, `insert_disk`, `add_disk` (path only, data NULL, as RetroArch); `--disk-index N`
(set_initial_image before load_game; cores without it, such as PUAE, get the disk put in after the first frame);
ready says `"can_swap":true`, ready/load say `disk_control`. Test core: a disk list from the game or its .m3u, option
`testcore_disks` = ext|basic|none, state in RAM 32-36. Four new protocol tests.

**PUAE, read from libretro-uae (fetched to /root/lwt/puae-src, read only).** `puae_floppy_multidrive` (enabled|disabled,
default enabled): disks 2-4 of the .m3u go in DF1-DF3 (`floppyNtype=0`), skipping "Save Disk" labels; there is no drive
count option, the list's length is it (MAX_FLOPPY_DRIVES 4). `puae_chipmem_size` auto|1|2|3|4 (×512K),
`puae_bogomem_size` auto|0|2|4|6|7 (×256K, slow/trapdoor; the old code wrongly said `puae_slowmem_size`),
`puae_fastmem_size` auto|0|1|2|4|8 (MB). Presets: A500 = 0.5 chip + 0.5 slow (and "auto" for floppies = A500),
A500OG = 0.5 chip only. A set gets `puae_bogomem_size=2` only when the model has under 1 MB (not chip memory: 1 MB chip
needs ECS). .m3u lines `FILE|LABEL`, `#SAVEDISK:NAME`, `#COMMAND:`, `#` comments; disk control ext with labels and
paths but `set_initial_image` NULL; swaps act on DF0 only. VICE: same dc code, labels, `vice_floppy_multidrive` (default
disabled, left so: C64 sets swap in drive 8). Hatari and Fuse take .m3u and give disk control; Fuse uses the initial
image; neither reads `|LABEL`, so their lists have none.

**Tested (Linux).** Helper: `cargo test --release` (all 16) and clippy -D warnings. Limoniter: disk_sets (ZIP order,
picked disk, lone/other-machine ZIPs, named and .m3u sets, swap/restart choice, replies), machine_launch (3 disks →
DF0-DF2 with labels, A500OG → bogomem 2, auto/A500/A1200 nothing, first disk moved, saved options win, 5 disks listed,
Spectrum list unlabelled), retro_host with a shell stand-in helper: ZIP of three disks → args carry multidrive and
1 MB, two swaps without restart; 0.1.3 stand-in → restart with disk 3 first, Drive A falls back; Drive A adds the set.

**Windows** (cargo.exe in wt/diskswap26-win): clippy -D warnings clean; disk_sets, machine_launch, retro_host and
retro tests pass (34; the stand-in helper tests are Unix-only). The helper's own tests weren't run on Windows.

**Not tested.** No real PUAE/VICE/Hatari/Fuse/DOSBox Pure core or real disks here: that PUAE boots Amazing Tunes II in
three drives, that the extra drives and 1 MB are seen, that swaps reach the emulated drive, that `add_disk` with a path
only works in PUAE (it reads `info->path`, so it should). The panel buttons were not clicked in a test or screenshot
(they call the tested `pick_disk`).

**To try it.** Build the helper (already built here: `/root/lwt/retro-helper26/target/release/limoniter-retro`, 0.1.4;
on Windows `cargo.exe build --release` in a copy of that folder on H: gives `limoniter-retro.exe`). Don't replace the
installed one: start Limoniter with `LIMONITER_RETRO_HELPER` set to the new helper's path (Windows: `set
LIMONITER_RETRO_HELPER=H:\...\limoniter-retro.exe` then start limoniter.exe from that prompt). That's used unless a
helper was picked with Settings, **Choose helper…**; if one was, pick the new one there instead and the old one again
afterwards. Then open one of the three ADFs (or a ZIP of them) and press F9 for the Amiga: the panel shows Disk 2 ▸.
# pcmachine26: the PC put together (0.26)

## The card slot interface (for pcvideo26 and pcsound26)
`src/pc/card.rs`: `trait Card` (a card in a slot) and `Slot` (given to `plug`: `cpu_hz`, `sample_rate`,
`sixteen_bit`; `slot.dot(clock)` for 14.318 MHz dots, `slot.us(clock)`). A card gives `ports()` and `memory()`
(inclusive ranges; asked again after each port write it answers, so windows can move), `option_rom()` (its address;
the bytes come through `memory_read`), `io_read/io_write`, `memory_read/memory_write` (bytes, with wait states,
all at the processor clock), `run_to(clock)` (called before each cycle it answers and at least once a frame),
`irq()` (bitmask of IRQ 0-7 held up), `dreq()` (bitmask of DMA channels 1-3) with `dma_read/dma_write/terminal_count`,
`picture()` -> `Option<Picture>` (RGBA, width, height, aspect; the first card with a picture is shown, else the
board's CGA/MDA), `frames()`, `take_sound()` (stereo `[f32; 2]` at the slot's rate), `reset`, `save/load` (bytes),
`describe()` (debugger lines), `as_any/as_any_mut`. Put a card in with `Pc::plug(Box<dyn Card>)` (machine.rs).

## The machine, BIOS, ROMs and panel
- `src/pc/machine.rs`: `Pc` (Cpu<Board>), `Board` implements the CPU's `Bus`: RAM, ROM at F0000, our disk ROM at C8000,
  PIT/PIC/DMA/refresh/PPI/keyboard/speaker/765 FDC/XT HDC/CGA/MDA, the PC1512's extras (`src/pc/amstrad.rs`: plane
  mode 3DD-3DF, mouse 78h/7Ah, RTC 70h/71h) and the cards. Models 5150, 5160, Compaq Portable (CGA drawn as 8x16
  green text, `amstrad::compaq_text`), PC1512 (8 MHz 8086). Save/Load state is an in-memory `Snapshot` (the CPU isn't
  Clone, and no other built-in machine writes state files). Debugger: registers, disassembly (cpu_view), Step, Step
  over, breakpoints by linear address, memory, I/O log.
- `src/pc/bios/bios.asm` (own BIOS, assembled by `src/asm/x86` on first use, `pc::bios`) and `bios/disk.asm` (8K
  hard disk ROM at C8000 for the XT controller, tables patched for the disks attached, so it works with IBM's BIOS
  too). Written from the IBM Technical Reference's interfaces; no IBM code. `src/pc/loader.rs`: a boot sector that
  runs one .COM (INT 20h/21h 00,01,02,06,07,08,09,0B,25,30,35,4C) when no DOS disk is chosen.
- `src/pc_roms.rs`: the person's ROMs known by contents and sum (IBM 8K sum zero + model byte FF/FE + "IBM"; COMPAQ;
  Amstrad 16K or two interleaved 8K chips; BASIC 32K or four 8K chips with its banner). No hash lists fetched. Kept via
  rom_store, chosen in `pc.txt` (also the DOS disk and a fresh machine's model).
- `src/pc_host.rs`: panel, F9 (`Target::Pc`, offered first for Machine::Pc), the saved-machine question routes to it
  (`machine_question_for_built_in_pc`), saved machines' hard disks on the XT controller (written back every 3 s and when
  switched off). ROMs and DOS disk are chosen on the panel, not in Settings (as the Mac does).
- Shared files changed: `src/pc/keyboard.rs` (`code_for_char`), `src/pc.rs`, `run_host.rs`, `machine_host.rs`,
  `app.rs` (panel call, module), `popout_host.rs`, `one_sound_host.rs`, `trainer_host.rs`, `live_host.rs`, `main.rs`.

# pcsound26: AdLib, Sound Blaster, MPU-401, Tandy/PCjr sound (0.26)

New modules in `src/pc/` (all implement `card::Card`; time inside them is in 14.318 MHz crystal ticks, `slot.dot(clock)`):
- `opl.rs` (+ `opl/tests.rs`): YM3812 (OPL2) and YMF262 (OPL3), a port of ymfm's OPL code (BSD-3, notice kept in the file).
  `Opl::new(Revision)`, `write(offset, data)`, `read(offset)`, `read_status()`, `run(ticks, |tick, l, r|)` (a sample every
  288 ticks, timers counted in input clocks), `generate()` (one sample as ymfm's).
- `sound_out.rs`: `SoundOut` (levels set at crystal ticks -> band-limited steps -> host-rate stereo frames, AC-coupled).
- `adlib.rs`: `AdLib` (388h-389h, no IRQ).
- `blaster.rs` (+ `blaster/tests.rs`): `Blaster::new(Settings { model: Sb1|Sb2|Pro|Pro2, base, irq, dma }, rate)`;
  `settings.blaster()` gives the BLASTER string ("A220 I7 D1 T3") for the machine to put in AUTOEXEC/the environment.
  `midi_out` collects bytes from DSP command 38h (not routed anywhere yet: the machine could feed them to an `Mpu401`).
- `mpu401.rs`: `Parser` (MIDI bytes -> `Message`), `Synth` (engine with 16 `midi_play::sounds::as_asked` parts, channel 10
  drums; the SoundFont from `midi_song::chosen()` read on a thread and swapped in when ready), `Mpu401` (330h/331h,
  IRQ 2). `plug` makes the synth at the slot's rate (no SoundFont in tests).
- `tandy_sound.rs`: `TandySound::new(Model::Pcjr|Tandy1000, rate)`, ports C0h-C7h. **For the machine**: on each write
  to 61h call `port_b(value, tick)` (downcast via `as_any_mut`), and mix the speaker only when `speaker_heard()`.

Choices: DSP answers reset with AAh 20 us after the bit goes to 0; busy 2 us after each write; DMA bytes asked one per
sample (one per 2/3/4 samples for ADPCM), IRQ when the block's last byte arrives; Pro mixer levels heard relative to
its reset value (99h), 4 dB steps; OPL3 outputs A+C left, B+D right; DAC full scale 0.6, FM 1.0, speaker 0.5.
SN76496 noise uses the TI 15-bit register (`Variant::Bbc`). MPU-401 reset in UART mode leaves it without an ACK;
intelligent-mode commands are ACKed and ignored.

Tested: OPL2/OPL3 against ymfm itself (its C++ built in /root/lwt/pcsound26-wt from github.com/aaronsgiles/ymfm, never in
the tree): four register scripts (a piano, waveforms/feedback/vibrato/tremolo/KSL, rhythm mode, OPL3 4-op both banks
with all waveforms and outputs), first samples and an FNV hash of every sample identical; AdLib timer detection
(79 vs 81 us); SB reset/versions/E0/E4/E8/D8/F2, reset timing, single-cycle and auto-init DMA through pcboard26's 8237
(IRQ timing within 2%), pause/continue, 2-, 2.6- and 4-bit ADPCM values, silence, speaker switch, high-speed lockout,
Pro mixer and stereo, FM detection at +8 and 388h for each model, BLASTER string, the card through the `Card` trait;
MPU parser (running status, real-time, sysex, system common), UART handshake, a note heard through the engine and
released; Tandy pitch and the PCjr multiplexer.
Linux clippy (-D warnings, all targets) clean; Windows cargo.exe clippy clean and the 31 tests pass there too.
Not tested: any real program or game on the machine (the machine wasn't running yet), real hardware, real SoundFonts
in the MPU path (made instruments only), DSP command E2h (DMA identification: not done), the SB's MIDI in/UART modes,
the SB16 (left for the 286 release), Pro's input filter bits, save/load state of the cards (not done: `save` empty).

## pcmachine26: tested, not tested, to decide
- Tests (`pc::machine::tests`, `pc_roms`, `app::pc_host`): our BIOS boots a test boot sector that prints through
  INT 10h, reads sector 2 by INT 13h and reads a key by INT 16h (XT, and a 5150 with MDA); a .COM runs from the
  loader's floppy and reads a key; the PC1512's plane mode draws its 16 colours and reads a plane back; the BIOS and
  disk ROM assemble (sums zero); ROMs are known by content (made-up images: IBM sums, two PC1512 chips, four BASIC
  chips) and the choice is kept as text.
- Ignored `compaq_dos_211_boots_and_runs_interest_bas` (LIMONITER_COMPAQ_DISK, the person's own disk, run here only by
  the env var): Compaq DOS 2.11 boots on our BIOS to the date/time questions and A>, BASIC 2.10 starts, LOAD
  "INTEREST" and LIST work, PRINT 2+2 gives 4, but RUN and GOTO 10 both give "Syntax error" with no line number,
  exactly as DOSBox did. Two emulations agreeing suggests the file or this BASIC needing the Compaq's own BIOS; worth
  trying with the person's Compaq ROM (ROMs... on the panel). The test still asserts no Syntax error, so it fails.
- Found while booting it: floppy overruns when the disks advanced in long steps (now 8 us steps with the DMA
  between), and the BIOS changed data rate on any error (now only when no address mark was found).
- Ignored `trace_a_boot` (LIMONITER_TRACE_DISK, _MODEL, _FRAMES): every failing INT 13h with the FDC and DMA ports.
- Sound cards from pcsound26: AdLib, Sound Blaster (BLASTER set in AUTOEXEC.BAT with a DOS disk) and MPU-401 are
  checkboxes on the panel for a fresh machine (a saved machine's `cards` setting); port 61h writes go to a Tandy
  sound card's `port_b`, and the speaker is muted when its multiplexer says so. None of our four models is a PCjr or
  Tandy, so the Tandy sound isn't offered yet.
- Not tested: real hardware; the person's IBM/Compaq/Amstrad ROMs (none here: recognition tested on made-up images);
  BASICA with IBM's ROMs; DOS Plus/GEM on the PC1512 (its own BIOS calls not added: unknown which it needs); the
  PC1512 joystick key codes (from MAME's documentation, unverified); hard disks from saved machines booting (the disk
  ROM's INT 13h is untested beyond assembling); the Windows panel by hand.
- To decide: whether ROMs and the DOS disk belong in Settings as well as the panel; which models get Tandy sound.

# pcvideo26: EGA, VGA, the PC1640's Paradise EGA, PCjr and Tandy 1000 video (0.26)

New files, all in `src/pc/` (declared in `src/pc.rs` in a block marked pcvideo26): `ega.rs` (+ `ega/tests.rs`,
`ega/tests/bios.rs`) the EGA and VGA; `video_modes.rs` the standard modes' register tables and the DAC tables;
`video_bios.asm` + `video_rom.rs` our own video BIOS (option ROM); `video_card.rs` the EGA/VGA as a `card::Card`;
`pega.rs` the PC1640's Paradise EGA; `jr.rs` the PCjr's and Tandy 1000's video. Shared files changed: `src/pc.rs`
(module lines), `src/pc/font.rs` (`own_vga()`, an 8x16 font, added after `own_mda`). No editor files touched.

## For the machine agent (how to wire them)
- EGA/VGA: `Pc::plug(Box::new(video_card::EgaCard::new(ega::Model::Vga, ega::Monitor::Enhanced)))` (or
  `Model::Ega { kilobytes: 64|128|256 }` with `Monitor::Enhanced|Colour|Mono`). Ports and memory follow the card's
  registers (ask `ports()`/`memory()` again after port writes, as `card.rs` says). The ROM is at C0000h (`option_rom`),
  24K, signature and checksum good: the board's BIOS must far-call C000:0003 in its option-ROM scan. Its init moves the
  old INT 10h to INT 42h, sets INT 10h, 1Fh and 43h, the BIOS data area's 40:87-40:89, the equipment word's video
  bits, and sets mode 3 (7 on a mono EGA). IRQ 2 is the vertical retrace interrupt (`irq()` bit 2) when the CRTC
  enables it. Picture: `Picture { width, height, aspect 4:3 }`, sized by the mode (640x400 for 13h, 720x400 VGA text,
  640x350 EGA, 640x200 EGA 200-line; the 320-wide modes come doubled across).
- Ega's own time: `run_to(dot)` in 14.318 MHz dots (CPU clock x3 on the 5150); the card converts to its own dot clock.
- PC1640: `pega::Pega::new(Monitor::Enhanced, font::own_cga(true), font::own_mda())` (or the person's ROM fonts). Not a
  `Card` yet: the PC1640 machine should wrap it (`claims_port` 3B0-3DF, `claims`/`read`/`write`, `io_read/io_write`
  with dots, `run_to`, `ega.picture()`); our ROM (`video_rom::build(Model::Ega{256}, monitor)`) gives it a BIOS.
  `locked` fixes the emulation (the PC1640's switches).
- PCjr/Tandy: `jr::JrVideo::new(jr::Kind::Pcjr|Tandy1000, font)` isn't a card either: its picture is in system RAM,
  so the machine gives `run_to(dot, &ram)`, `io_read/io_write(port, value, dot, &ram)`, sends B8000-BFFFF accesses
  through `cpu_address()` to RAM, and sets `bank_base` (0 on the PCjr; the Tandy's video 128K). Picture like CGA's
  (`WIDTH`x`HEIGHT` RGBI dots, `picture()` RGBA). Our ROM doesn't cover these: their own BIOS modes 8-0Ah need the
  PCjr/Tandy BIOS (person's ROM) or the machine agent's INT 10h.

## How it's built
- Drawn a line at a time when the beam finishes each line, from the registers then: palette/DAC changes between
  lines show (raster bars), changes within a line show from the next. Start address taken at the vertical retrace
  start; panning read per line; line compare resets the address from the next line (and the panning with AC 10h bit 5).
- Not modelled: the EGA's light pen, the CRTC's horizontal blank/sync placement within a line (status bit 0 is
  "outside the displayed area"), the count-by-two and HRS line doubling except count-by-2/4 on addresses, the VGA's
  8-bit mode putting pixels through the palette (bypassed: mode 13h's palette is the identity anyway), the EGA's
  64K odd/even page bit, the CRTC's cursor skew, 360-dot VGA text at 350 lines (INT 10h 1200h BL=30h is accepted but
  text stays 400 lines). Memory wait states are a flat 1 (approximate).
- The PEGA's Paradise registers beyond AutoSwitch aren't known to me: it switches by the registers written, as
  Paradise's AutoSwitch cards do; the PC1640's own extension registers, if any program needs them, are missing.
- Video BIOS: INT 10h 00-0F, 10h (00-03, 07-09, 10, 12, 15, 17-1A), 11h (00-04, 10-14, 20-24, 30), 12h (10h; VGA
  30-34, 36h), 13h, 1Ah. Not done: 1Bh/1Ch (state), 10h/13h colour paging, 10h/1Bh grey summing, reading characters
  in graphics modes (08h returns 0), the EGA's and VGA's save pointer table (40:A8 left 0).

## Tested (`cargo test --release -- pc::ega pc::pega pc::jr`)
- Registers: write modes 0-3, latches, set/reset, rotate + XOR, bit mask, map mask, read modes 0 and 1, the EGA
  having no write mode 3, 64K planes wrapping, the VGA's protect bit, the DAC's ports and pel mask, the AC flip-flop,
  the retrace interrupt, save/load.
- Pictures from memory images: mode 13h, Mode X (and write mode 1 copying four pixels), mode 12h with the palette and
  colour plane enable, CGA mode 4 on the VGA, VGA text from a font in plane 2 (9th column, box drawing), the cursor
  blinking, the split screen (and its 10-bit line compare), panning 1-7 dots, the start address waiting for the
  retrace, the split screen resetting the panning; frame and line rates (70/60 Hz, 31.5/21.8/15.7 kHz), the status
  register's retrace (2 lines) and display (400 lines) as demos poll them; EGA monitor colours (brown in both).
- Our BIOS on our 8088 (option ROM start-up then INT 10h): teletype text and the font in the picture, the cursor,
  mode 13h and 12h pixels written and read (with XOR), characters in modes 0Dh and 4, scroll and write string,
  43/50 lines with the 8x8 font, EGA 350-line text and its 12h/10h answer, the VGA's 1Ah, the DAC through 10h, a
  200-line EGA and a mono EGA starting in mode 7.
- PEGA: CGA text, 320x200 with palettes and the status retrace, MDA text with underline and the 9th column, Hercules
  graphics (four banks, page 2, bit 7 of 3BAh), back to the EGA, locked.
- PCjr/Tandy: 320x200x16 from four banks of the CRT page, the palette and mask, 160x200x16, 640x200x4, text through
  the palette, the status register, the Tandy's CGA palettes and its 16-colour mode by 3DA/3DE.
- Looked at: `LIMONITER_PC_SHOTS=folder cargo test --release -- --ignored pc::ega::tests::bios::pictures` writes
  PNGs of our BIOS's VGA and EGA text (colours, box line, cursor), mode 13h's default 256 colours with a title, and
  mode 12h pixels with text over them; seen right on 23 Dec.
- Linux: clippy (CI's flags) clean, 35 tests pass. Windows (cargo.exe from wt/pcvideo26-win): clippy clean, the
  same 35 pass.
- Not tested: anything on real programs (Keen, demos) since no machine runs them yet; real hardware comparisons of
  the colours and the retrace's exact dot; the PCjr/Tandy against their BIOSes.
- Video from pcvideo26: Display "EGA/VGA" plugs `EgaCard` (VGA, enhanced monitor) in `Pc::new`; our BIOS's option-ROM
  scan now starts at C0000h (IBM's own PC BIOS starts later, so with the person's IBM ROMs a VGA may not be found).
  Test `a_vga_card_is_found_by_the_rom_scan`. Left for later: the PC1640 (Paradise EGA wrapping), Tandy 1000 and PCjr
  models (JrVideo wrapping, their INT 10h modes 8-0Ah, Tandy sound offered). `pc::ega::tests::bios::characters_are_
  drawn_in_planar_and_cga_graphics_modes` overflows at ega.rs:317 in a debug build (passes in release, its owner's).

# djthirds26
Keep in first/middle/last third: src/autodj_thirds_host.rs, rules in autodj_rules.rs (Wishes.thirds, THIRD_WEIGHT penalty in the search), saved on "third" lines (autodj.rs). Windows clippy/tests not run.

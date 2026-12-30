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

# PC1640, PCjr and Tandy 1000 as machines; settings; the HP 150 repair (0.26, 25 Dec 2026)

`pc::machine::Model` has seven. The PC1640 plugs `video_card::PegaCard` (our EGA ROM); a CGA or MDA mode register written
while the 6845's registers are the EGA's gets that card's standard timing (`Pega::sensible_6845`). The PCjr and Tandy have
`Board::jr` (JrVideo over `ram`, B8000h through its page register) and a TandySound card; our BIOS knows them by the features
byte (bits 1 and 2) and has modes 8, 9 and 0Ah, INT 10h AH 10h and the page calls (`jr_*` in bios.asm). The top 16K is kept
from DOS (40:13; 40:15 has all of it). Model byte FDh on the PCjr, 21h at FC000h on the Tandy. PCjr memory has two wait states
always, an average. The PCjr's keyboard and floppy are the PC's. Commander Keen 4 runs on the PC1640 and
TOPBENCH on the Tandy; FreeDOS's kernel starts on the PCjr, whose 128K is too little for its shell. No ROM of the three tried.

`machine_settings.rs`: a saved machine's settings form, for New and Settings. `media/hp150.rs`: the first sector is one all 15
of the person's good disks share, byte for byte; it's data, no code.

/root/lwt/pclab builds the PC alone and runs its 150 tests in seconds (com_floppy is a stub there, so one test fails).

# Send to Slack (0.26, 25 Dec 2026)

`slack.rs` (channels, words, posting), `slack_host.rs` (the box, the notices), `slack_settings.rs`. Incoming webhooks only: they
can post and nothing else. The address is a secret, so it's in the keychain, never in `slack.json`, and is taken out of errors.
A notice names a command by its program and first word only, as the rest can hold passwords. Tests never post. Not tried with a
real workspace yet.

A preview is built with LIMONITER_PREVIEW="0.26.0 preview 22" (and WSLENV=LIMONITER_PREVIEW when cargo.exe is started from WSL);
About and the start page show that. Everything that compares versions still uses CARGO_PKG_VERSION.

# Tests for the built-in PCs (0.26, 25 Dec 2026)

`pc_tests.rs` (what, where from, making the machine) and `pc_tests_host.rs` (the box). Files are pinned by size and SHA-256 and
kept in the data folder's `pc-tests`. The machine boots `start.img`, made by `pc/dos_floppy.rs`: our boot sector (KERNEL.SYS is
bigger than the 30K below 7C00h, so it moves itself to 1000:7C00 first), FreeDOS's kernel (the 8086 FAT16 build) and shell, and
RUN.COM, our starter, as SHELL=. With FreeCOM resident Area 5150 and Keen 4 run out of memory; with the starter they don't.
`pc/mouse_driver.rs` is an INT 33h driver for the Amstrad's mouse: it runs the timer at four times its rate to look at it.

Found by it: `hdc` gave a whole sector to the DMA at once, 2560 clocks of waits, and `biu.rs` panicked; one byte a call now. x86
jumps could go between their short and long forms for ever, and the last pass used the labels of the one before: a jump long
after six passes stays long, a Jcc before the 386 is always short, and labels that differ on the last pass give a warning.

Real runs: `LIMONITER_PC_TESTS=folder cargo test the_real_tests_start -- --ignored` (all six, 75 PC seconds each), and
`run_real_software` in `pc/machine_tests.rs` for anything else. GEM with GEM.CFG draws the same odd blacks in DOSBox: MONO.CFG is
the one for a CGA.

# Older Excel and Word files (0.26, 24 Dec 2026)

`src/compound.rs` (Microsoft's compound files: streams by name), `src/xls.rs` (BIFF5 and BIFF8 into tables, sharing
xlsx.rs's dates and number formats), `src/legacy_docs/word_ole.rs` (Kind::WordOle; Word 6/95 and 97 to 2003). The pages are
made by `word_win::assemble`, which Word 1 and 2 share. A paragraph's properties are looked up at its end mark, not letter
by letter: in a fast-saved file its words can lie among another's. `.xls` files are looked into before they go to the data
viewer (`data_view_host::is_data_file`), as many are really HTML or text.

Checked against: the person's enps_tests.img (Excel 95, Excel 97, a fast-saved Word 95; never in the tree), and 17 Word and
24 Excel files from Apache POI's test data (not kept), word for word with antiword and xls2csv, which skip rich-text cells
and couldn't read seven of the documents. Not read: see IDEAS. A small crate that builds the readers alone in seconds is
/root/lwt/xlslab.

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
FAT32 and disks over 504 MB formatted.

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
  BASICA with IBM's ROMs; DOS Plus on the PC1512 (its BIOS calls, INT 15h 0 to 6, added 25 Dec 2026; FreeGEM runs); the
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
# djbus26: LimAmp DJ audio, step 1 (buses, routing, cue)
Built from wt/BRIEF-26-djbus.md and the person's spec wt/SPEC-limamp-dj-audio.md.
## Where it is
- Settings, Sound, **DJ routing** (a block of its own, `Special::DjRouting` in settings.rs): preset, the matrix
  (output, device, channels, fallback "If lost", meter, status, Tone), headphones volume, Cue/Master blend, master and
  booth levels, split cue, buffer (10-200 ms), "Look for devices again" (also retries lost devices), per-device rate,
  channels, buffer, latency, underruns and drift (ppm), the status line, and a Sound devices list (channels, rates,
  formats with bits, buffer range, what the driver opens).
- LimAmp's main menu, **DJ routing**: the presets, and "Cue the player in the headphones".
- Auto DJ tab: a lit **CUE** button under each deck's letter (A, B).
## Code (all new modules but small hooks)
- `src/audio_bus/`: mod.rs (Output, Strip, Block, Program), ring.rs (lock-free SPSC f32 ring of atomics + Feed with
  underrun/played/period counters), routing.rs (Target, Channels stereo/mono, presets, the check and leak rule, file
  lines), mix.rs (BusMixer with 10 ms ramps, test tones), drift.rs (Hermite resampler steered by a PI loop on queue
  fill), backend.rs (trait Backend/Stream for cpal now, an ASIO helper later), cpal_backend.rs (always opens a device by
  name), engine.rs (Core: open/route/lose/tick/publish; Running: the "dj-audio" thread), awake.rs (Windows
  SetThreadExecutionState on the mixing thread), setup.rs (Setup in `dj-routing.txt` beside the settings, Controls as
  atomics), panel.rs (Settings page, LimAmp menu items, CUE button), fake.rs + tests.rs (tests).
- Hooks: theme_audio.rs (Ring.decks: each deck's pre-fader sound kept in step with the mix through the limiter's delay;
  `Mixer::render_block`, `want_taps`; `Engine::open` starts the buses when a DJ routing is chosen, `follow_setup`),
  theme_music_host.rs (one call to `follow_setup`), settings.rs (one row, one Special, one draw arm), limamp_host.rs
  (one menu line), autodj_tab_host.rs (one line for the CUE button), main.rs (`mod audio_bus`).
- Standard playback (the default) never starts the buses: LimAmp's old cpal path is unchanged.
## FEATURES entry (added, under LimAmp)
See FEATURES.md "**DJ routing**".
## IDEAS
Done row "LimAmp DJ audio, step 1 ... | 0.26 |" and a B row "For 0.27: LimAmp DJ audio, the rest".
## Tested (Linux, fake devices: tests in src/audio_bus/tests.rs and theme_audio's)
- Ring order, wrap, room; underruns counted only once primed.
- Every preset passes the check; Laptop DJ names both devices (never "default").
- Leak rule: Headphones on Master's pair or half of it, on Booth's or a deck feed's channel, Preview following Master,
  the default device resolved to the same device by name, the system's default becoming the headphones' device; follow
  chains; missing channels; missing devices kept but still checked by name.
- Spec point 1: Deck B cued with its fader closed is in Headphones only; Master, Record, Booth exact at every frame.
- Blend, two decks cued, split cue, headphone volume local, Record before the master level; ramps (no step bigger
  than 1/480 of full scale, cue in over ~10 ms); test tone on its output alone.
- Engine: Professional DJ channels 1-2 vs 3-4 exact; split mono; latency = queue + device buffer.
- Device loss: cue device unplugged, Master plays on without a break, status Lost + line; a fallback onto Master's
  channels is refused at loss time; a fallback to a spare device is taken; Master's device lost leaves the headphones.
- Preset switching (five routings in turn, with leaking variants refused and the old kept) with a silent Master: no
  sample on any public channel.
- Venue hardware missing: output Unavailable, others play; plugged in and retried, it plays.
- Drift: second clock +300, -300, +50 ppm for 10 simulated minutes, and 44.1 kHz headphones against 48 kHz at +100
  ppm: no underruns, queue within half to one and a half of its mark, correction converges to the clock error.
- theme_audio: decks' own sound in step with the mix (limiter delay), before Auto DJ's fader, mix unchanged by taps.
Also: Linux clippy (-D warnings) clean; full Linux suite 9225 passed; Windows cargo.exe clippy clean and the 18 tests
pass (H:\Limoniter\wt\djbus26-win). Screenshot of the Settings page checked (fits the page after narrowing).
## Not tested
- Any real sound device (WSL has none): cpal enumeration, opening by name, WASAPI shared, a real unplug's error
  callback (DeviceNotAvailable), real buffer sizes and underruns, two real USB devices drifting.
- SetThreadExecutionState (Windows only): compiled by cargo.exe clippy, never run against a sleeping PC.
- The CUE button on the Auto DJ tab and LimAmp's DJ routing menu were not screenshot.
## Left for 0.27 (IDEAS row)
WASAPI exclusive, ASIO helper, the per-deck mixer, limiter/LUFS, Preview and the beat click, Auto DJ manual hand-over
and private rehearsal, venue presets, MIDI learn, external mixer return feed, confirm on close mid-set.
## For the person to decide
- Split cue puts the cue in the left ear and Master in the right (as Serato does); say if it should be the other way.
- If a DJ routing can't start at all, LimAmp stays silent and says why (Master is never moved to another device by
  itself); the alternative would be falling back to Standard playback.

# drives26: a control for each drive, disks put in specific drives

**Built.** The panel's `Disk N ▸` and `Disks…` are replaced by one button per drive (`DF0:`..`DF3:`, `Drive 8`, `A:`,
else `Drive 1`; `disk_sets::drive_label`), showing the disk in it or "empty". Its list holds the set's disks (one in
another drive: "(in DF1)", and picking it swaps the two), Empty, and Choose a file…. `disk_sets::Disks` now has
`drives: Vec<Option<usize>>` (the table, from `SetLaunch.drives` at launch and from each answer), `kind`, and
`change(drive, Target, can_swap) -> Change {Swap, Eject, Restart(layout), Nothing}`; `at` is gone. DF0 with a 0.1.4 helper
swaps (`insert_disk`) or empties (`eject`) live; any other drive, a disk swapped with another drive's, or an old helper,
restarts: `SetStart.first` became `order` (the whole drive layout) plus `extra` (files chosen), `prepare_set` takes the
layout (`&[Option<usize>]`, empty = the set's own order), and `RetroRun::pick_drive` / `pick_file` give the layout to
restart with (`restart_drives`). The button's hover says "DF1 can only be changed by starting the machine again".

**Choices.** Only PUAE makes several drives from a set (`most_drives`: 4 for Amiga); VICE (multidrive off), Hatari, Fuse
and DOSBox Pure show one drive. For an ST this means only A: (B: is not fed from the list; unchecked in Hatari's core).
A playlist has no gaps: a restart with an empty drive leaves the other disks out of the list (or, with DF0 empty and DF1
filled, closes up), and disks left out can then only go in by a restart. Choose a file… in DF0 adds it live (`add_disk`,
`insert`); elsewhere it restarts with it appended to the set.

**Drive light: not done.** PUAE reports its LEDs through `RETRO_ENVIRONMENT_GET_LED_INTERFACE` (libretro-core.c ~3288,
`RETRO_LED_DRIVE0..3`); retro-helper26 doesn't implement that environment call (nor does any ready/frame message carry
drive activity), so it needs a helper change first. Left out.

**Tested (Linux).** disk_sets (table, live/restart choice, swaps, eject, answers, labels, single drive), machine_launch
(layouts, ejected drive leaves disks out), retro_host with the stand-in helper (table after launch, DF0 eject and swap,
DF1 and swapped drives restarting with the new order, old helper, Drive A, single-drive C64). **Not tested:** real PUAE
(that a list of fewer disks makes fewer drives, that `eject`/`insert_disk` work in DF0), the buttons by click.
# exeinfo26: programs described in File properties (0.26)

New modules: `src/file_kinds_exe.rs` (entry, `READERS` list, shared helpers, `report`, `report_bytes`, `sections_of`),
`file_kinds_exe_amiga.rs` (hunk files), `file_kinds_exe_dos.rs` (.COM and MZ), `file_kinds_exe_new.rs` (NE, PE, LE/LX),
`file_kinds_exe_tests.rs`. To add a format (Atari ST .PRG, C64, Mac, ELF, Mach-O): a module with
`read(&Ctx) -> Option<Report>`, one line in `READERS`. IDEAS has the row.

Shared files touched (small): `file_kinds.rs` (one `.or_else`), `main.rs` (four `mod` lines), `image_browser.rs`
(field `program`, `program_kind()` called in `draw`, `view()` passes it), `panels.rs` (`ImageView::program`, shown after
"Chosen in it"). A file chosen in an image is read (under 16 MB) and run through `report_bytes`; tables become rows.

Own hunk walker rather than `asm::hunk::read_executable`: that one drops debug/overlay/object hunks and counts nothing.
Cruncher info comes from `amiga_crunch::recognise`/`sections`. Not done: LE/LX imports listing, NE resources, PE
rich header, a PE's certificate check, ELF etc. Packer/compiler marks are only the strings I was sure of (DIET's "dlz"
and EXEPACK's message are the least certain); COMPACK and ICE weren't added (no signature I could vouch for).

Tested: unit tests build an Amiga program/object/library, COM (jump, UPX, PKLITE, text, too big), MZ (header, overlay,
renamed .COM, LZEXE, PKLITE version, DOS/4GW, Borland), PE32 with imports and a version resource, NE, LE, and cut-off
files. Not tested: real files (an ignored test reads `LIMONITER_EXE_FILES="a.exe;b.com"` and prints the reports), PE32+
and .NET (code only), the panel on screen (no screenshot taken).

# repairfile26: Replace a damaged Amiga file from other disks

New: `src/media/write/amiga_replace.rs` (all the logic and tests), `src/image_replace.rs` (the browser's list, folder
box, background search and candidate rows). Shared files touched: `media/write/mod.rs` (module line),
`amiga_repair.rs` (`Repair.replaced`, printed in `preview` and `report`), `image_browser.rs` (field `replace`,
`BrowserAction::RepairWithFile`, `repair_open_image_with_file`, one call in the repair panel), `main.rs` (mod line).

How it works: `Damage::of` finds the file by path, reads its data-block list and notes which blocks are bad (gaps, or
for OFS wrong header/checksum). `find` walks a folder (ADF, ADZ, ZIP of them; 8 deep) and, per disk, looks up the same
path; identical copies on several disks are one candidate (`from` lists them). Score: same size +100, every intact block
equal +1000 (else minus), `$VER:` major version among those the disk's other libs/devs/c/l/top files carry +50 (else
-30), same header date +20. `repair_with_file` writes only bad blocks when decisive, else every block (warning note);
a candidate needing a different block count is refused. Written blocks leave the gap list, then `amiga_repair` runs as
usual (bitmap, other damaged files removed). The folder is remembered in `<data folder>/repair-set-folder.txt`.

Tested: made-up OFS and FFS disks (two candidates, identical copies merged, right one chosen, patched bytes equal the
original, wrong one allowed with warning, wrong size refused). Ignored test with LIMONITER_REPAIR_DISK/SET on the
person's Kampfgruppe.adf and Workbench set: passed; Workbench 1.2 (8 disks, one entry) ranked first, 32 of 32 intact
blocks equal, only the bad block written, the repaired copy reads back whole. Not tested: the window itself (no
screenshot), ZIP sets, DMS, HD disks in a set. Candidate $VER often absent on 1.x files, so version is weak evidence.

# machpanel26: the Machines panel (0.26)

**Built.** Window, Machines (also View's panels and Retro, Machines, Machines panel). `src/machines_panel.rs` (new: what a
drop does, `decide`/`words`/`hover_words`, the `Carried` payload, `drag_source`), `src/machines_panel_host.rs` (new: the
panel, rows, drops, the choice box, Start/Stop/Settings/Folder, a machine run inside), `src/hd_copy.rs` (new: copying a
file onto a PC FAT image or an Amiga .hdf, with or without RDB, into a folder made if missing; `format_amiga` for tests).
The panel docks like Greaseweazle's (`docking::show`), open and dock kept in `machines-panel.txt` beside the settings.
Rows: running sessions (Stop, Show here), saved machines (Start with their first floppy, Settings… = the Machines box,
Folder… = `setting.drop-folder`, default `DOWNLOADS`, "" = top), built-ins (Start fresh: empty BASIC listing, Mac tab,
PC with the chosen DOS disk or a small .COM that says to drop something, Amiga with a blank ADF; 2600/Vectrex need a cart).
Drops: egui payload `Carried` (tabs and a disk image's files, only while the panel is open, through a drag-only handle laid
over them) or `PathBuf` (Explorer), and desktop files (hovered for the words, dropped via `drop_on_machines_panel` by the
rows' rects from the last frame). Program → Run (a running row is stopped first, then `run_on`; built-in PC/Amiga rows
run fresh without F9's saved-machine question); disk on a running PC → `PcRun::insert_dropped`, Retro with a set →
`RetroRun.dropped` (taken by `retro_panel` as a drive button's file), Retro saved without a set → `drive_a_change`, Mac →
`mac_take_files`; disk on stopped → start with it; any file on a saved machine with a disk → `hd_copy::copy_onto`.

**Shared files touched (marked).** `app.rs` (field, mod, side panel and window calls, the drop chain, main window skips a
machine shown in the panel, tab drag handle, screenshot step `machines-panel:right|left|float|start=NAME`), `menus.rs`
(`Flag::MachinesPanel`, three menu rows), `image_browser.rs` (row drag handle), `pc_host.rs` (`floppy_labels`,
`is_saved`, `insert_dropped`), `retro_host.rs` (`dropped` field), `mac_host.rs` (`mac_take_files` split out of
`drop_on_mac`), `run_host.rs` (`target_name`, `target_named` now `pub(super)`), `media/write/amiga.rs` (`format` for any
size with bitmap extension blocks, `open_partition`, bitmap pages past 25 followed), `media/write/mod.rs`
(`amiga_partition`, `amiga_format`), `main.rs`.

**Tested (Linux).** `machines_panel::` (every decision: program, disk stopped/running with one, several and no empty
drives, copy free/busy, program on a saved machine = run or copy, refusals, folders, 64 MB), `hd_copy::` (FAT 10 MB
into DOWNLOADS, replace, top, mtools' mdir agrees when installed; Amiga FFS 16 MB and 64 MB with RDB and 16 MB plain,
unformatted refused, nested folders, 200 KB file read back; a 64 MB partition's bitmap extension block and free count),
`app::machines_panel_host::` (the panel lists a running Spectrum started from it and shows it inside, Stop; a .COM run on
the PC by a drop, refused on the Spectrum; a floppy dropped on a running PC goes in B:, then with both full the choice
asked and A: replaced from a disk image's bytes; a text file copied onto a saved PC's disk, the folder changed, refused
while locked). Existing Amiga writer tests (and xdftool's check) still pass.

**Not tested.** Dragging by hand (tabs, Explorer, a disk image's list, the desktop on Windows/WSLg): egui's payload and
the drag handle over click-only widgets were not exercised in a test, only the drop decisions and actions; the hover
words drawn while dragging; the Amiga and C64 rows (no core here) and dropping onto a running PUAE (needs the helper);
the Mac row with a ROM; an .hdf formatted by a real Amiga (only ours); docking a machine's own resizable panel inside a
narrow dock (it is clamped to the dock's width).

**To decide.** Whether Start on a built-in machine should open a tab for it (it does now: sessions belong to a document);
whether the panel should open docked at the right the first time (it does).

# disknotes26: notes kept with a disk image (0.26)

New module `src/disk_notes.rs` (+ `disk_notes_tests.rs`): `Name.adf.notes` beside any file (UTF-8, first line may be
`Serial: ...`), `read/write/join/split`, `follow` (rename carries .notes and .missing), `copied`, `bin_question`/
`bin_companions`, `found_in_notes` (search), `Editor` + `draw` (File properties' Notes section).
Hooks (small): greaseweazle_host.rs (serial/notes fields, `draw_notes`, written when a read finishes and on Name this
disk when the boxes aren't empty; the boxes live in the window, so closing it forgets them), greaseweazle_identify.rs
(rename uses `follow`), panels.rs (Notes section after Information; `Properties::notes`), image_browser.rs (note mark with
the notes as hover), workspace_host.rs (Explorer rename/delete, Go to file search), file_tools.rs (Rename, Recycle Bin),
explorer.rs (filter search). Curate's `transfer` already moved every `name.*` side file, so .notes goes with it.
Not done: Limoniter has no Explorer copy or Save as that copies a whole image, so `copied` is unused outside tests; the
Greaseweazle boxes aren't saved between sessions; the search reads notes files of the listed files on each keystroke.
IDEAS: no row to move (none existed). Tested: disk_notes unit tests, a fake-gw read test; not tested with a real disk.

The analogue synthesizer (0.26) is a kind of the same `fm::patch::Patch`, not another instrument, so files, history, the
roll, samples and keyboards needed nothing of their own. `whole SYNTH` says which (0 FM, so old files read as before).
- `fm/analogue.rs`: oscillators (from `waves`' tables, a pulse is two saws), noise, `mix` -> `Voice::drive` -> `finish`
  (the ladder, no delay in its loop, tanh at its input; then the amplifier envelope). The filter runs at the fast rate,
  and FM's `Voice::filter` (FILTER, STEEP) isn't used. The amplifier envelope is run by `envelopes[0]`.
- One note at a time (`MONO`) is in `fm.rs`: `take_over` moves the sounding `Voice` to the new key's place (`go_to`), and a
  held key left without one has `waiting` set, so the engine keeps its place; `let_go` goes back to the latest.
- Another synthesizer goes in `Synth::ALL`, a branch in `Voice::tick`, its settings before the LFOs, `synth/ui/full.rs`
  (`sections`, `beside`, `alone`, the route menu), a `draw_*` in `surprise.rs`, and sounds at the end of `sounds::ALL`.
- Trying the sound without building Limoniter: a small crate whose `src` links to `engine`, `fm`, `limamp_vis.rs`,
  `midi_made.rs`, `sound_pitch.rs` and `synth/{surprise,arrange}.rs`, with `tr`/`tf!` stubs, builds in 12 seconds.
- `fm/phaser.rs` is run by each note, all at one place in the sweep (a new note takes `turn` from one that sounds): being
  linear, that's one phaser over the whole, and the sends hear it.
- Hard sync (`begin_again`) works its wave out as it goes and rounds each jump over two samples (polyBLEP).
Not done: ring modulation, and an oscillator as a filter's modulator. The sounds were set by measuring.

# The built-in Amiga (0.27)

- The chips and the machine are the `amiga/` crate, the 68000 `m68000/`; neither knows of Limoniter. The design, and what's to be
  measured on a real one, are in DESIGN-aaa.md.
- `src/amiga_machine.rs` runs it on its own thread: the panel sends `Ask`s and takes `Shown` (picture, sound, lights). The speaker stays
  with the panel, since a sound stream can't go to another thread everywhere. In tests and screenshots it's held, and `run` moves it on.
- `src/amiga_machine_host.rs` is the panel. Kickstarts come from the cores' system folder, where Set up the Amiga puts them.
- What was chosen is in `built-in-amiga.txt` beside the settings, never among them.
- For a picture: `run-amiga:FRAMES` in LIMONITER_SHOT_STEPS, with an .adf open.
- Drive speed: "As fast as possible" isn't in the chips. `Hardware::tick` waits half a millisecond after a DMA read is asked for, then
  `Board::hurry_disk` puts the bits through Paula's own disk logic in one go. A program that reads bytes itself (DSKBYTR), and the head's
  steps, are as slow as ever.
- To do: the sound's own pace against the speaker's (nothing evens them out but the queue).

The blitter giving way (30 Dec 2026): `Agnus::kept_waiting` counts only the clocks the blitter itself has kept the processor waiting, and the
blitter is busy from the write to BLTSIZE. A real one is said to count every clock the processor waits, and to show busy late when the copper
starts a blit just then, so that a copper WAIT for the blitter needs writing twice. Not changed yet: see IDEAS.

Saved states (30 Dec 2026): the `kept/` crate's `Kept` trait and derive (`macros/`) keep every struct of a machine field by field, in order.
`Kept::SHAPE` is a number made of all the fields' names and types, so a state only goes back into a program whose machine is the same inside.
- **A new field in a machine is kept without a thought.** A struct needs `#[derive(limoniter_kept::Kept)]`, which the compiler asks for. What
  mustn't be kept (a ROM, a file, a function, a debugger's things) has `#[kept(skip)]`, and stays as it is in the machine it goes back into.
- `amiga/src/tests/states.rs` runs each machine on, puts it back in another and runs that on: every byte has to be the same.
- `src/amiga_state_host.rs` is the file and the State menu. A state holds the floppies, but only names the hard disk and the CD.
  The file: `Limoniter Amiga` and a byte 1, `About::SHAPE`, then one raw deflate stream of `About`, the machine's `SHAPE` and its fields.

Sizes and models (30 Dec 2026): `aa::machine::Kind` is the A1200, A3000, A3000+ and A4000. An A3000 is `Set::Ecs` on the 32-bit board, with Lisa told
to be a Denise (`Lisa::new(older)`). The A4000's IDE is at $DD2020 and its interrupt at $DD3020 (`gayle::BIG_PORT`); there was no Commodore A4000
Kickstart to try it with, only AROS's, which starts on it. An unaccelerated machine's fast RAM is an autoconfig board at $200000.

LimStart 1.3 (29 Dec 2026): `data/limstart/limstart-1.3.rom` is a copy of `/root/limstart/build/limstart-1.3.rom`, an option of the A500's
to try it with. Bundled with 0.27 (the user's OK, 30 Dec 2026), built from a clone's last commit. Copy the ROM again for a newer one, and change its README's date; its source stays where it is, and nothing about it is
written here.

Its debugger (29 Dec 2026): `src/amiga_own_debug.rs`, on the machine's own thread, for every model.
- The machine crates give it `amiga/src/debug.rs`'s `Debugged`: an instruction at a time (`one`), registers, memory looked at with nothing
  disturbed, and what the chips are doing. `m68030/src/watched.rs` is the bus that tells of data read and written. A machine with nothing to
  look for runs by its own `frame`, and none of this is in its way.
- The program is found by its code: when the PC comes to the first hunk's bytes (the relocated longs left out), the rest follow from the
  segment list before each hunk. So it works with any Kickstart, and nothing of the system's is looked at. Its return address says when
  it has ended.
- To the window it's `amiga_debug`'s `RemoteDebug` like FS-UAE's, so there's one panel; `Shown.live` says it's ours. Conditions, hit counts
  and watchpoints are judged on the thread. Marks come from every open document that's part of the program (`parts_of`), and the assembly is
  the run's own, kept in `Shown.assembly`, so editing the source meanwhile does no harm.
- Watched memory that the blitter or a drive writes is found by looking again after each instruction, for the first 64 bytes.
- A crash (vectors 2, 3 and 4, and in the program 5 to 8, 10 and 11) stops it with the registers from before the instruction, unless the
  handler is the program's own. On the 68040 and 68060 a late write's bus error is laid to the instruction it came at.
- The DSP3210: `Stops` in `amiga/src/aaa/dsp.rs` holds the card before an instruction and the machine is stopped after the processor's next.
  Its lines are in `Assembly::dsp`, by the address given to `.org` or INCDSP and the instruction found there, so code moved elsewhere than that
  address has no lines. Its breakpoints have no conditions yet.

Testing it (26 Dec 2026, on SAE demo disks 2–47 read from flux): `amiga/src/tests/machine.rs`'s ignored `a_kickstart_starts` runs a
disk with `AMIGA_ROM`, `AMIGA_ADF`, `AMIGA_FRAMES`, `AMIGA_OCS`, `AMIGA_CLICKS` (700r,900l,1500k52: buttons and keys by frame),
`AMIGA_SHOTS` (from,every,folder: PPM pictures) and `AMIGA_LOG` (frame,file: every chip register written, with the beam's place, and
the chip memory in file.mem). Faults it found, each with a test: the blitter made the copper miss its WAITs; the copper's wait for
the blitter (bit 15 of the second word clear) was left out; the buttons' pins were held high; a window opening at line 0 or at
places 2 and 3 never opened; a copper restarted with its DMA off took its list's address too early. Not faults: SAE 20's boot block
wants Kickstart 1.2; SAE 45's MagFields sets its interrupt before the blitter's mode, and crashes about one start in four.

The AAA Amiga (27 Dec 2026): `amiga/src/aaa/` (Andrea with the copper and blitter, Linda, Monica, Mary) and the `m68030/` crate. One clock
there is a bus cycle; the 68EC030 has its own. `amiga_machine.rs` holds either machine as `Whole`. What the document leaves open is marked
"(Chosen.)" in the source. Old screens come a line lower than on ECS, as the document has it.
- `aaa_boots` (ignored, in `aaa/tests.rs`) runs a Kickstart, disk or program: `AAA_ROM`, `AAA_ADF`, `AAA_PROGRAM` (no ROM, started 4 bytes in),
  `AAA_FRAMES`, `AAA_NTSC`, `AAA_OUT`, `AAA_DUMP` (address:longwords, both in hex).
- `src/starters/amiga_aaa_tests.s` is the menu of the AAA Tests disk. Its 24-bit, HAM10, sprite and copper tests open a 640×480 screen of the
  system's and put a copper list of their own over it (`Own`, `Top`, `Go`, `Give`); closing the screen puts the system's back. HAM10 is HAM8's
  bit with ten planes. A plane's pointer is even, so a byte plane moved by single pixels needs a second copy one pixel along; and a wide sprite's
  width must be in SPRxPOSX before its first fetch of the frame, which the copper list sees to.
- The same disk's three "Copper:" tests are of what only AAA's does (28 Dec 2026). 80 registers filled by one MOVE on every 31 kHz line is what
  fits with a 640-byte picture; 42 when each colour is a MOVE of its own. **What a WAIT does to a list:** it ends the level, so COPPRI, COP3LC
  and COP4LC are the level below's again after it. Ask for COPPRI after every WAIT, and have a called list with a WAIT in it come back by
  COP2LC/COPJMP2. A wait for one exact place (bit 31 of its second half) works on whichever line, so such a list can be called at any height;
  the core compares all the pixels a bus cycle passes, not only its last. `Alone` must own the blitter, and set its colours once its own list is on.
- The demo is `src/starters/amiga_aaa_boing.s`. Its ball is drawn in bands: the solid middle copied, only edges and shadow blended, since
  the blitter has about 240,000 BUSCLKs a frame at 640x480. The copper starts each blit; the list is built the frame before.
- `a_program_goes_on_a_floppy` (ignored, in `amiga_machine_tests.rs`) makes an ADF that starts a program.

Kickstart 3.3 (27 Dec 2026): `src/kickstart/*.s`, assembled by `src/kickstart33.rs` when first wanted, at $F00000 beside the person's own
3.1 (40.63 or 40.68). It never holds a byte of Commodore's: it finds 3.1's modules by name and works through published calls and fields.
- `aaa memory` adds the upper 2 MB of chip RAM and the fast RAM. `graphics.library` 43 copies itself to fast RAM (so nothing in it may have an
  absolute address in it but pointers to data), lets 3.1's own begin with a longer table, and puts its calls in front of 3.1's.
- A chunky bitmap: bm_Pad is $AAA0 and the bytes a pixel (1 or 2), every plane pointer is the pixels', bm_Depth is what was asked for (8 at
  most: Intuition has no room for more), and the longword 16 bytes before the pixels leads to the pens' table.
- Modes: $00AA9000 640x480, $00AC9000 800x560, $00AE9000 1024x768 and $00BA1000 320x240 in 256 colours, each but 1024x768 +$10000 in 32,768 (its lines are too short for the bus to bring 2048 bytes;
  a line that isn't finished never moves the picture's pointer on, so the first is shown all the way down). DevCon 1993 gave a single system no 1024x768 at all.
- New calls (a6 GfxBase, version 43): -1080 ReadChunkyPixels, -1086 WriteRGBPixels, -1092 ReadRGBPixels, -1098 FillRGB, -1104 LockChunky,
  -1110 UnlockChunky; their registers are in `kick33_blits.s`.
- 3.1 never knew AA's Alice here, so SetChipRev says so itself. 28 MHz screens (super-high, DblPAL, Multiscan) have their copper lists made again
  as longwords (`kick33_fine.s`). A copper list changed for one of the other form must be started with COPJMP, or the old one goes on wrongly.
- Screens pulled down: `Show` (`kick33_view.s`) makes one copper list for up to 8 viewports of a view, in one of two rooms used in turn, from
  the back one at the top to the front one. Each begins in a gap (`GapOf`, what CalcIVG answers) with all its registers and its 256 colours by one
  copper MOVE, the copper before all else on the bus. G_SHOWN says where in the list each one's picture address and colours are. Intuition hides a
  screen behind by asking CoerceMode, so that's answered for ours if lines are sent as often; all of them are then shown on the front one's monitor. Intuition writes $8020 to DMACON after
  each move, which ends the sprites' longwords, so the list asks for them again before the first is fetched.
- 32,768 colours in ScreenMode: DimensionInfo's MaxDepth is 15 for the modes of two bytes a pixel, but only when the ROM or the ScreenMode
  program asks (`Deeper`): Personal Paint refuses a mode deeper than 8 and falls back to a PAL screen. Intuition then opens a screen 15 deep and asks
  GetColorMap for 32,768 colours; it's given 256, and told 8 for its depth in its own frame (its gadgets' pictures have no room past eight planes),
  and AttachPalExtra's count of pens is kept to 255. The pens are still 256; the rest are for programs that write pixels themselves.
- Each of our monitors has a MonitorSpec of its own (`SpecOf`), in gb_MonitorList: Personal Paint reads its name. The extension may run from a copy
  in memory while the addresses in its tables are still the ROM's: never subtract a `(pc)` address from one of those.
- F9 on an `.hdf`: `run_amiga_hard_disk` (`amiga_machine_host.rs`) runs before `runnable()`; `Own` holds that run's model and disk, so the settings
  aren't touched. `disk_take.rs` knows hard disks, copies them on a thread (`.part` until whole) and keeps `hard-disks.txt`, those F9 may write
  to. `Claim` (`disk_take.rs`) keeps two machines in one window from having the same image. A PC's goes by
  `run_pc_hard_disk` (`pc_host.rs`), told by its partition table (`is_pc_disk`); `HardDisk::keep` writes back only the pieces changed.
- Limits: a chunky screen and a television's can't be in one display; old high resolution screens and 8-bit chunky ones scroll across in steps of two
  pixels; Flood isn't done on 32,768-colour screens, and 3.1's own goes astray on planes wider than 1024; 140 ns pixels can't be beside 35 ns ones; a television's double-scanned modes ($21008 and its like) aren't there.
- 3.1 finds a genlock by whether the beam goes on with ERSY set, so it stands still unless `set_genlock` says there's one.
- Speed: the 68030's cache holds 256 bytes, so the drawing loops are kept short and written for each kind. OS Bench (`starters/amiga_bench.s`)
  measures it, and `AAA_PROFILE=1` with two frames in `AAA_FRAMES` gives the clocks each instruction took between them.

Accelerators (`amiga/src/accelerator.rs`): `Pace` ties the processor's clock to the board's (colour clocks on AA, BUSCLKs on AAA, 7 MHz clocks on
the older ones) from a moment both are known at, so the rate can change as it runs. AA and AAA machines take `accelerator` in their `Setup`;
an older one has a `Card` (`machine/card.rs`), a 68030, 68040 or 68060 on the 68000's 16-bit bus with autoconfiguring memory at $200000. Memory costs are chosen
(60 ns RAM), not a real board's. **Unlimited** is a rate that `tune` moves after each frame so that making one takes four fifths of its time; it's told
the time, so the library stays free of clocks. While the processor's stopped its clock jumps to the board's next, or an idle one would
cost the most. With none fitted every number is as before. `AMIGA_ACCELERATOR=50`, `unlimited`, `68040-40`, `68060-50` or `68lc060-75` gives one to the tests run by hand.

The 68882 (`m68030/src/fpu.rs`, its arithmetic in `float.rs`; `State::fpu`, none by default, when its instructions are line F ones): work is done with 128
bits and rounded once, so answers are right to the last bit, functions too. `src/tests/fpu_answers.rs` is from a separate program with 700 bits. The real chip's
functions are a few bits out, and Motorola never said which, so ours aren't the same there. Its exceptions wait for its next instruction. FSAVE keeps
which one is waiting in a place of our own. The states of a busy chip are never made, and one from elsewhere is a format error.
The 68030's MMU (`m68030/src/mmu.rs`, `Model::M68030`; the plain AAA machine stays a 68EC030): both caches are looked up by logical address, so only what
goes to the bus is translated, and a processor without it is as fast as before. `State::translating` says whether there's anything to translate; call
`Cpu::mmu_changed` after changing the registers from outside. The test that matters runs 60,000 random instructions with every page missing, brings each
in from the bus error's handler, and compares with a run that had none. `AMIGA_MMU=1` puts every access of the machines run by hand through it.

The 68040 (28 Dec 2026): `Model::M68040` in the same crate, `forty.rs` (caches, MMU, faults, its own instructions) and `forty_fpu.rs`. An FPU in `State::fpu` makes it
a 68040 and none a 68LC040.
- The instructions are the 68030's code, compiled a second time for a bus with `FORTY` set (`OfForty`), so neither asks which it is as it runs and the 68030 is no slower.
  `OfForty` hands every method of `Bus` on: a new one with a default body must be added there too, or the 68040 quietly gets the default.
- The data cache holds writes back (copyback), so memory isn't always up to date. Whoever looks at memory from outside calls `push_everything` first. A device that moves
  memory by itself says so with `Bus::moves_memory`, and the cache is written out and emptied before it does, as the chip's bus snooping would see to. The AAA's hard disk does.
- 68040.library maps only what a real Amiga could have there: chip RAM, memory in the system's list, $BC0000-$BFFFFF, $D80000-$DFFFFF and the ROMs. Anything of ours at another
  address stops answering once it's loaded, without an exception.
- What its FPU hasn't got is for Motorola's package, inside 68040.library: line F with a format $2 frame, and vector 55 for denormals and packed decimals, with FSAVE's frames holding
  the operands. FRESTORE of one the package has put right finishes the instruction. Overflow and underflow are always exceptions. One kindness: an FMOVE to an integer that doesn't
  fit stores the 68882's answer rather than an exception every time.
- `tests/package.rs` compares it, with the package, against our 68882 on random instructions: `FPSP=file cargo test --release -p limoniter-m68030 package -- --ignored`. The package
  isn't here (it's Motorola's; NetBSD has its source, which our own assembler takes). What it does its own way is listed in the test. FSQRT of a denormal comes out as an FMOVE, which
  is Motorola's slip and not ours. Its table of constants also says what the 68882's ROM has: log10 2 and e a last bit low, log10 e exact.
- The MC68040 User's Manual couldn't be had, only the Programmer's Reference Manual, so the clocks are the well-known ones and approximate: a taken branch 2, most instructions 1,
  FADD and FMUL 3 to 5, FDIV 38, FSQRT 103. Access errors with several writes waiting are simpler than the chip's.
- Checked with Kickstart 2.04 and 3.1 on the older machines and the A1200, and 3.3 on the AAA: `CPU` says 68040 68882 with copyback, and sines and packed numbers are right.

The 68060 (28 Dec 2026): `Model::M68060`, with `sixty.rs` (faults, registers, clocks, pairing, branch cache) and `sixty_fpu.rs`; the rest is the 68040's code, compiled again with
`Bus::SIXTY` set. Without `State::fpu` it's a 68LC060. Written from the MC68060 User's Manual, and the clocks follow it, less closely where three things wait for each other.
- One stack for the supervisor, a format $4 frame for access errors with why in its last long word, and every fault begins the instruction again, writes too.
- What the chip leaves out goes to vector 61 (64-bit MULU, MULS, DIVU and DIVS, MOVEP, CMP2, CHK2, CAS2, CAS that isn't aligned), 60 (some of the FPU's addresses), 55 or 11.
- **What the card does** (`Sixty::card`, set by `Accelerator::processor`): Kickstart doesn't know this chip. Its tasks begin with an empty FPU frame of four bytes, and the 68060's are
  twelve, so the FPU's off after a reset, and a 68060.library turns it on. Until a library has taken vector 61 from Kickstart, vector 61's instructions are done for it (2.04's clock
  has a 64-bit division, and AAADoom multiplies with one), and with the FPU off FSAVE -(An) and FRESTORE (An)+ are an empty frame of four bytes (2.04 takes a 68040 always to have an FPU).
- **The card's ROM** (`src/kickstart/card060.s`, assembled by `kickstart33::card_060`, about 62 KB) is our 68060.library: at $F00000, where Kickstart 2.04 and later look for modules, or at
  $E00000 when our 3.3 extension has that place, which begins it (`CardTag` in `kick33.s`). Kickstart 1.3 doesn't look, and goes on as above. It takes the vectors for Motorola's
  package (`vendor/060sp`, as Motorola released it; its licence lets it be passed on with its notice whole, so don't edit those files), replaces exec's Switch, `ex_LaunchPoint` and
  CacheControl, and turns on the FPU, both pipelines, the store buffer and the branch cache. Memory that isn't the chips' is copyback: by DTT1 if it's all above 16 MB, or else by MMU
  tables (8 KB pages) that keep the chips' own places out of the cache.
- 64-bit MULS.L and MULU.L of a program go a short way of our own (`Whole` in `card060.s`), not through the package: AAADoom does more than a thousand a frame. All the ways
  of addressing it takes were compared with the package's on 480,000 pairs, flags too. DOOM's `-timedemo demo1 -tics 400`, 27 Dec's build: 68040 at 40 MHz 20.4 frames a second, 68060 at 50 21.8, at
  66 26.6, 68LC060 at 75 30.1, 68030 at 50 9.1, and the AAA Amiga's own 68030 at 25 4.6 (Low detail 6.4).
- Kickstart 3.3 moves the system's stack to fast memory (`MoveStack` in `kick33.s`). 3.1 makes it before the AAA machine's fast memory's known, so every trap and interrupt was on
  chip memory's time: a 64-bit multiply took 835 clocks, and takes 192.
- It also makes an empty library called 68040.library, so that SetPatch finds that and not Commodore's on the disk, which would stop the chip.
- RESET (a reboot) doesn't reset the processor, so the card does it (`card_restarts`): FPU and MMU off, and the data cache pushed.
- Commodore's 68040.library by itself stops a 68060, as on a real one. Checked with MMULib's 68060.library, 680x0.library and mmu.library (Aminet, util/libs) and SetPatch 40.16 changed to open
  680x0.library, as its guide says; and with no library at all on 1.3, 2.04, 3.1 and 3.3. None of those files is here.
- Checked with Motorola's own tests of its package, and against our 68882 with it: `SP060=folder cargo test --release -p limoniter-m68030 68060 -- --ignored` (the folder has the
  `.sa` files; NetBSD has them). `SEED=1` and so on gives other numbers, so that several can run at once. What the package does its own way is listed in the test.

The AAA Amiga 5000 (28 Dec 2026): `Model::A5000`, the AAA board with a stock 68040/33 and 8 MB of fast RAM at $07800000 (`Setup::fast`; it always ends at $08000000, so 4 MB is

A machine's full screen (28 Dec 2026): `full_screen.rs` and `full_screen_host.rs`. Every machine's panel draws its picture through `Screen::show`; in the full screen window the same panel is drawn, its picture in an area over everything else, so its clicks, keys and held mouse are the panel's own code. The window is an egui viewport on the monitor asked for (`with_monitor`, winit's order). Only the main window can list the monitors, so a request waits for the next frame's `full_screen_look`. The remembered one is in `full-screen.json` beside the settings, found again by name, size and place. Before a machine changes windows it lets go of the mouse and keys (`leave_window`). The teaching machines have no picture and no full screen.

On a 68040 or 68060, a program that takes the Amiga over must set the caches their own way: the 68030's `$0909` in CACR switches them off, and what's been copied is lost if it hasn't been pushed. Nor has the 68060 a 64-bit multiply once the system's stand-in has gone. The boing demo does both right since 28 Dec 2026.

The DSP3210 (28 Dec 2026): `dsp3210/`, its own crate, from AT&T's *Information Manual* (1991) alone; no other emulator, and none of AT&T's tools, was looked at. `lib.rs` is the processor, `float.rs` its numbers, `asm.rs` an assembler in AT&T's syntax (`examples/dspasm.rs` is it as a command), and `tests.rs` has the manual's printed encodings. `disasm.rs` writes instructions back, and gives only what assembles to the same word (it tries). `rules.rs` is the manual's section 4.4: the three orders of instructions that aren't allowed are errors, along jumps and round loops too, and late answers are warnings, down the page only, which `.late` puts off. The emulator does what a careless program expects with all three of those orders, so only the assembler finds them. The pipeline is kept, as programs need it: an accumulator reaches the multiplier three instructions late, a store memory four late, a branch waits for one, and conditions on the float unit are of four instructions ago. What the manual leaves open is chosen where it's marked: how the smaller of two numbers added is shifted (cut off), and too large a result (the largest). The serial port isn't there, nor the boot ROM: `boot` does what the manual says that does.

`amiga/src/aaa/dsp.rs` puts it on the A5000's board (`Setup::dsp`): $DD0080 to control and $DD005C to look, as Commodore's AA3000, and $09000004 and $09000000 as on a card. Fast RAM costs it 5 clocks a longword (100 ns) and video RAM and ROM 14; the 68040 waits while it has fast RAM, but it takes no cycles from the chips. It can't see the custom registers or the CIAs, and doesn't look into the 68040's caches, so programs empty those (`CacheClearU`) either side of sharing anything outside video RAM.

What keeps up with a real one (28 Dec 2026). A song on the A5000's Workbench took 18.7 ms of emulating for each 16.9 ms frame and now takes about 10.5 (idle 8, now 5): `run_dsp` is no longer called for every clock the processor passes, but at each of its memory accesses and otherwise every `E` of the board's clocks (`dsp_due`); a stopped accelerator dozes (`doze`) till an interrupt or 400 clocks, not 4 at a time; the DSP keeps what an accumulator had been (`was`) instead of copies of all four, and goes straight to its own memory for whole words (`own`); Monica has a short way for pictures with no sprites, HAM, second playfield or genlock; Linda tests bits; `beam_on` and both kinds of sound channel return at once when nothing's due; and the `limoniter-amiga` and `limoniter-dsp3210` crates are compiled with one codegen unit. Check a change to any of these with pictures and sound from a build before it: they were the same to the byte, and 32 s of the song were the decoder's samples with no gap.

AAA in Limonite Paint (29 Dec 2026): `Kind::Ham10` has 256 base colours and values of ten bits, `control << 8 | data`, with HAM8's meanings for the control. All HAM values are `u16` in memory for it. Its ILBM is ours: ten planes in HAM8's order (the data's, then the two of the control; the chips want those two first) and the plain HAM flag in CAMG. There's no "Edit HAM values" for it, because an indexed layer has eight bits. In an OpenRaster file its values are a grey PNG twice as wide, upper byte first. A 16-bit picture is `TrueColour` with a `depth` of 5: the layers keep what was painted and `levels_show` in `flatten.rs` makes the five bits of each, filled out to 255, where the chips leave the lower three at 0. PackLut is only a cell rule (4x4, two colours). Its presets are the sizes that the chips' bus can bring.

AAA's raw exports (30 Dec 2026): `paint/aaa_pack.rs` makes the words, planes and blocks, and `raw::likely` picks what each preset is most likely wanted as. HAM's two control bits are planes 1 and 2 for the chips, where an ILBM has them last. `the_chips_show_what_paint_exports` and `the_chips_show_the_sprites_paint_exports` (`aaa_manual/tests.rs`) assemble each export's source and compare every pixel on the emulated chips with Paint's; the first found that Monica's HAM8 cleared a gun's lowest two bits, where AA (and now she) keeps them.

AAA songs (30 Dec 2026): `Target::Aaa` is an .xm of eight tracks with a block after its last sample (`LimAAA8`, `tracker/aaa.rs`) for the channels, sides, volumes, divider and each sample's exact rate (`Slot::exact`, which counts only while the relative note and finetune are what's nearest to it). E8x is `Fx::Mark` in one. `tracker/aaa_ticks.rs` runs the ordinary player and writes down every tick; `aaa::pack` keeps what's different from the tick before, as 68020 code (`Writer::Processor`) or copper MOVEs (`Writer::Copper`), each list once. A sample's next block or loop is written a tick after it began, when the chip has taken up the last (`follow`), so what's before a loop is made at least two ticks long (`place`). `data/aaa-replay/replay.i` jumps to the lists; its a1 is $DFF000 and a2 is `LT_Less`, with the volumes put by from 4 on for fades: the lists depend on that. Data-as-code took 110 clocks a tick on average where a copying loop took 216. The tests play songs on the emulated chips and compare them with the tracker's player; `real_modules_on_the_chips` (ignored) does it for the modules in testmedia and prints the lines each takes. A label in front of IFNE and the like used to be dropped by our assembler; it's kept now.

The AAA Tests' Mandelbrot (28 Dec 2026): `Set` in `src/starters/amiga_aaa_tests.s`, with a GadTools window for the screen (chunky ones only), iterations and what draws it, and a box in the screen's shape to drag. The place is kept to 60 bits after the point (`MiddleX`, `MiddleY`, `Height`). There are four ways to work it out, chosen by the processor's flags: 28 bits with 64-bit products for the 68030, the FPU, products by halves for a 68060 without one, and `dsp-mandelbrot/`, whose program is in the starter as `DspProgram`. After changing a `.dsp` there, run its `build.py` (`--check` says whether the two agree). Its loop is eight instructions a round, ordered so that each multiplication finds the old x and y in an accumulator (three instructions late) or in memory (four). `aN = aM - aN` goes through the multiplier, so it doesn't clear an accumulator that has just changed. The whole set at 320x240 and 64 iterations: 68030/25 14.7 s, 68040/33 3.2, 68060/50 1.3, DSP 1.24. It can also be drawn by its edges as Fractint's boundary tracing did (`ByEdges`; **T** on the picture): 7.2 s on the 68030/25 and 1.5 on the 68040/33 for the same picture, about as long as by rows on the DSP, which is asked for a pixel at a time. A grid of pixels worked out first finds islands inside an edge; smaller ones are painted over, under 1 pixel in 100. Don't call `DisplayBeep` before painting with pen 0 on a 32K screen: it's lit then, and that colour stays.

In the editor (29 Dec 2026): `src/asm/dsp3210.rs` gives the shared assembler a whole `Assembly` by `Isa::whole`, as nothing in its line-by-line reading suits this language. `INCDSP` in `src/asm/mod.rs` calls the same crate, puts the DSP's files after the program's own so its mistakes are in them, and defines its labels as `Label_name`. F9 on a `.dsp` finds the source beside it by `takes_in`. The messages are the crate's, in English. When the rules were first checked, some fifty places in DSPlayer and the Mandelbrot used a register in the instruction after its load: they've been put right, the decoded sound is as near ffmpeg's as before, and the decoder is 3,020 of 3,552 bytes.

`src/speaker.rs`: `Flow` keeps 70 ms waiting (more if the system asks for big blocks), begins only once that's there and again after running dry, and plays up to 0.4% faster or slower to stay at it. A machine with a thread of its own pushes through a `Feed` (`Speaker::feed`), so its sound doesn't wait for the panel to be drawn; one run by the panel uses `Speaker::queue` as before.

Sprites never start in the vertical blank: `on` is cleared on every line up to the one their first control words are fetched on (Agnus, Alice and Andrea alike). RSI's CeBIT '90 has a list that ends in $07C0, which says line 7, and its moon was in pieces every other frame when that counted.

DSPlayer (`dsp-mp3/`, `make`; the 68000's GCC and dspasm): `layer3.c` reads headers, side information and scale factors on the 68040 and makes a job a frame; `decode.dsp` does the rest, Huffman codes to samples, in 3 KB of the DSP's own memory with the filter bank's history beside it; `player.c` is the window and the ring of sixteen frames that Mary's fifth and sixth channels go round by themselves (the system only knows of the first four), or that the 3000+'s codec plays. `all.sh DIR` puts every MP3 in a folder through the DSP and through ffmpeg: at 8 to 48 kHz, mono and stereo, they agree to within the rounding to 16 bits. Shared (intensity) stereo is written but there was no file to try it with. The Huffman codes, window and band edges in `standard.json` are the standard's own numbers. It takes 72 to 80% of the DSP's time for stereo at 44.1 and 48 kHz, and at worst 110% in a single frame, which the ring makes up for; half the matrices could still be folded once more.
at $07C00000). Kickstart 3.3's `MemInit` looks for 16 MB at $07000000 and then 8 at $07800000, by writing there and seeing that it isn't $07C00000 again. An accelerator chosen in the panel replaces the 68040.
AA and AAA machines also take ROMs of 1 MB: the first half is at $E00000, and the machine starts from the second at $F80000.

`kick33-spec/` (CC0) says what Kickstart 3.3 adds to 3.1, for whoever writes another ROM with the same calls: `SPEC.md` (its version is on the second line), and K33Test, a disk that asks a machine 939
questions, with the answers expected. **No change to 3.3's calls until the specification and the test have it first**, and the number goes up. LimStart's written from that and never from this ROM's source.

Saved Macintoshes are kind `mac`. `mac_host.rs` runs them: `setup(saved)` gives the `Chosen` one starts with (its description's `model`,
`memory`, `rom`, `floppy`, `second-floppy` over the shared ROMs) and `change` writes a change back to where it belongs, so nothing a saved
one does touches `mac.txt`. Its battery's memory is in its folder, its `Lock` is held by `Running`, and its tab is a `mac_tab` with `mac_saved`.
`mac_drive.rs` makes a hard disk ready: the driver descriptor block, a partition map, our own driver (`mac_drive.s`, assembled as it's
used; its partition's place is patched in) and an HFS volume (`mac_format`). `disk_take::before` puts the same before a bare volume as it's
copied in. The driver tells the System of its disk from its first `accRun`. `real_macs_use_the_driver` (ignored) tries it on real ROMs.
`mac_machine/scc.rs` says it's hunting (status bit 4) whenever a channel is set up for SDLC, as nothing ever sends it a flag. LocalTalk
takes that for a free line; with the bit clear it defers for ever and System 7.5 hangs at the first notch of its bar.

Workbench in ROM (`kickstart/kick33_disk.s`, `kickstart33::rom_with_disk`): the person's floppy, deflated in pieces of 32 KB, from 32 KB into
the extension ROM. `rom.device` unpacks the pieces that are wanted (it keeps up to twelve) and shows them as a write-protected hard disk,
`ROM:`, with a boot node of priority -20, so 3.1's own rules start it only when no floppy can be. A whole Workbench 3.1 disk comes to about
446 KB of the 491 KB there are. It's never shipped. `kickstart33::workbench` looks for a disk named Workbench3.1 in the usual Kickstart places
and keeps a copy beside the Kickstarts (`workbench31.adf`), as does choosing one in the panel.

Its name and version: `kickstart33::over` changes the copy of 3.1 in memory (the copyright line, the insert-disk screen's words, the header's
version and the checksum), and MemInit sets exec's lib_Version to 43. SetPatch then takes 3.1's memory pools for fixed ones, since it mends
them only in exec 40, so `kick33_pools.s` has pools of our own.

The hard disk (`amiga/src/aaa/harddisk.rs`): a port at $D80000 (spare in every Amiga, and among what a 68040.library maps, as $EA0000 was not) that moves blocks to and from memory, a machine of ours and not a copy of any

The CD-ROM drive (`amiga/src/aaa/cdrom.rs`): a port at $D80100 beside the hard disk's and used the same way; the registers are in `kick33-spec/SPEC.md`, which LimStart follows too, so change it there first. Tracks and sound begin at $D80124; the drive plays by the machine's clock, and is mixed in at half scale. `src/kickstart/kick33_cd.s` is `cd.device` and the ISO 9660 file system behind `CD0:`, in the extension ROM. What's worth knowing: `CdStarts` in `kick33_cd.s` looks at the disc as the ROM starts, and gives its boot node priority 2 (after DF0:'s 5, before the hard disk's 0) if there's a boot block or `S/Startup-Sequence`; if not, the node is never started from. DOS sends a name such as `C:List` whole, with the lock `C:` stands for: the file system goes from that lock, and from the root only if the colon's first.
- The volume list is changed with `AttemptLockDosList` only, and packets are answered between tries: waiting for it stops the machine for good if whoever holds it is waiting for `CD0:`.
- It reads at double speed (asked for by the user, 29 Dec 2026): 150 blocks a second by the bus's clock, into 64 KB of its own, going on ahead after a read. Then it interrupts, and the driver has it all moved at once. It isn't put in memory as it comes because a program could be writing beside the buffer meanwhile: the 68040's and 68060's caches would write that line back over what had come. `CdRom::fast` (the panel's **CD: as fast as possible**) leaves the waiting out and changes nothing else. Seeking takes no time, so files spread over a disc load sooner than they would for real.
- `cd.device` keeps reads in a list, does 32 blocks at a time from its interrupt, and answers them then, so `SendIO` comes back at once and `AbortIO` works. Everything else is still done at once by who asks.
- A volume outlives its disc while a lock or a file on it is held, and is the same one when the disc's back (its root, size, date and path table say so).
- xorriso's Joliet directories (and so many people's discs) have a `..` that points at themselves. The parent is checked, and found by the path table when it's wrong.
- `src/cd_drive.rs` opens images and this computer's drives. A disc in a ZIP is unpacked into memory as it's put in, before the panel goes on, so that it's there as the ROM looks for one to start from. A ZIP with several has its first CUE sheet used. A real disc's length is from its first descriptor, as a device has none; a watch looks at that descriptor every second and a half and passes discs in and out. Windows lets anyone read `\\.\E:` raw, in whole blocks (seen, not as an administrator, with an image Windows had mounted; no real drive has been tried yet, nor macOS or Linux).
- Tested with a program that walks a disc and sums every file (`/root/lwt/cdtest`), on plain, Joliet, Rock Ridge and BIN images made by xorriso, with discs swapped and taken out under it, on both machines.

Music CDs: `amiga/src/aaa/cue.rs` reads CUE sheets, `cdrom.rs` plays, `kick33_cd.s` has Commodore's sound calls (numbers and structures from the NDK's `devices/cd.h`) and one of ours, 64, that reads sound. `src/kickstart/kick33_play.s` is the player. What's worth knowing:
- At power-on a disc whose first track is sound gets a boot node of priority -10, after the hard disk and before the ROM's own Workbench (-20). Its boot code runs the player in the starting task and then goes back, so that the next node's tried. In a running system `CD0:`'s process starts a task that waits for a task named Workbench. `cd_Shown` keeps it from opening again for a disc it's been closed on.
- Each frame the picture is moved outwards and round by 13 bands and then 10 columns (two shears and a zoom), averaged with a neighbour in the first pass and darkened by one step in 31 in the second. Wide pieces go much faster than narrow ones, since bursts are by 16-byte lines. BLTPRI is on while it draws: a processor waiting on DMACONR otherwise takes every other turn of the bus, and it's a third slower. About 21 frames a second on both machines.
- With another screen in front it draws nothing and goes on playing.
- The ROM's own code may now be 48 KB, and a packed Workbench disk begins at $F0C000.
- The same sound comes in by Mary's disk input (`amiga/src/aaa/mary/digital.rs`), in the CD mode of the document's section 9.1.7.3, once +$44 of the drive's port puts it there. To have it: DSKPLLF $16B84618 and DSKPLLP $182804A4 (the document's, without the test reset), ADKCONX $80000DFB, DMACONX $80000210, DSKSYNCX $9C, DSKPTX and DSKBKPT the first two buffers, DSKGAP how many sectors << 12, and DSKLENN $80000300 twice for a block of 192 pairs. Anything set otherwise and nothing comes, as the chip would hear nothing it knew.
  - The document's example has 384 for the length, which is a block's longwords; the register counts words, and the controller waits for the next mark after each sector, so 384 would lose half the sound.
  - It names DSKHDRPTX as the next buffer's pointer in the example, and DSKBKPT in the registers and in Andrea's table of cycles. DSKBKPT is what we have.
  - Chosen: the interrupt after a sector comes once the next one's first longword is stored, so that DSKBKPT can be written at once. At the sector's end, as the example has it, there'd be 11 microseconds before the old value was used.
  - Validity, subcode and sending aren't done (the subcode is all 0). The old disk registers and the ROM go on as they did, but no floppy is read while +$44 is set.
- Only Windows can read sound from a real drive (`mod music` in `src/cd_drive.rs`), and that's untried: there was no drive to try it on.

An AAA machine's floppy drives are all high-density ones (`Drives::with`, and `AmigaRun::start`), whatever's kept for the other models.

Floppies are written (`amiga/src/machine/floppy.rs` is what's on a disk, `drive.rs` the drives). An image is encoded a track at a time as MFM, an Amiga's or a PC's layout by its size, and a track that's been written on is decoded back into it; a track of any other layout can't be kept, is counted (`strange`), and the person's told. Only a disk Limoniter made is writable, which is the user's rule: `src/own_disks.rs` keeps the list in the data folder (`own-disks.txt`), each path with when its file was made, so another file under the same name isn't trusted. Add to it wherever a floppy image is made. The machine's thread writes a changed disk to its file, in place, once nothing's been written for up to a second, and at once when it's taken out, put back, or the machine stops. With drives as fast as they can be, a whole write is done at once (`rush_disk`).

A high-density disk turns at half speed until Mary's FASTB is set with FASTA clear, and then at full speed. Those are bits 7 and 8 of ADKCONX's *longword*, not of its high half. The document's table of rates (WRITEPER) and its table of sectors disagree on which of the two is for which disk; the first is followed. 0.5 microseconds a bit (both set, for 4 MB disks) finds nothing. Kickstart 3.3 uses the full speed since 0.27.1: `full_speed_floppies` in `src/kickstart33.rs` has 3.1's trackdisk.device start and end each track by way of `TrackGo` and `TrackEnd` in `kick33.s`, which set FASTB for a unit of 22 sectors and put FASTA back afterwards. The same places are in 40.60, 40.63 and 40.68; a ROM without them stays at half. 450 KB took 480 frames from power on and not 920. MFM.device (PC disks) goes to the chips itself, and is still at half.

The basic AAA model is the **Amiga 1600** (the user's name for it, 30 Dec 2026); saved machines from 0.27.0 say `Amiga AAA`, which is still read. Its id in settings is still `aaa`.
real controller. Longwords: 0 "AAAD", 4 blocks, 8 the first longword; write $C block, $10 how many (128 at most), $14 address, $18 1 to read or
2 to write; $18 reads 0 for done, 1 for failed. `rom.device` unit 1 is `DH0:`, boot priority 0; unit 0 is the ROM disk.

The clock (`amiga/src/rtc.rs`) is an MSM6242B at $DC0000 on every model, going by the function it's given (local time). On Kickstart 1.x it gives the
years from 1900 (126 for 2026), which no real chip does: 1.3's SetClock knows no year before 78. SetClock also waits a second and a half to see
the seconds move, so a headless run that's faster than life needs a wall clock that is too.

Floppy drives (`src/floppy_drives.rs`): the DISKS box and what's in each drive, shared by the Amiga's panel and the PC's, which do what it asks.
An Amiga drive's identity is read from the ready line, a bit at each selection after its motor's turned off: 0 for an ordinary one, $AAAAAAAA with a
high-density disk in, which turns at half the speed and has 22 sectors a track. The Amiga and the PC's BIOS count drives only as they start.
For a picture: `run-amiga:FRAMES` then `disks:1 2`, which adds DF1 and DF2 and opens the box.

The genlock: the chips mark the pixels a video shows through (`ZD`), `Shown` has them with no alpha, and the panel paints a
`video_play::Player` behind. Real ones lose the picture of a program that never sets ERSY; ours doesn't mind. For a picture:
`run-amiga:FRAMES|VIDEO`.

The Amiga 3000+ (28 Dec 2026) is the A1200's machine with `Setup::big`, from Haynie's *A3000+ System Specification* (facts only) and Western Digital's WD33C93A data sheet: `aa/big.rs` (Gary+ and Ramsey), `aa/scsi.rs` (the WD33C93A, the DMA controller and the drives, which never disconnect) and `aa/codec.rs`. Things worth knowing:

- It needs an A3000 Kickstart (`kick40068.A3000`; 3.1.4's `kick46143.A3000` starts too, but wants its own Workbench disk, as it keeps icon.library there). Kickstart has nothing for the DSP and nor has ours: programs use its two registers, so nothing had to be added to the ROM.
- Without a WD33C93 that answers, `scsi.device` waits for ever and there's no picture at all.
- The hard disk is SCSI's sixth, and the whole drive, with its partition table. The AAA machine's port has the partition alone: give `amirun` a file without its first cylinder there, or the system stops with 8000 0008.
- The DSP's serial port (`dsp3210/src/port.rs`) moves whole words, when what's wired to it says. BIO bits 3 and 4 choose the device and bit 5 says data or control. The codec begins each frame with SY high, takes its rate in its control mode, and is mixed half and half with Paula. The DSP must be run while the codec plays though it's idle (`Card::running`).
- DSPlayer looks at Lisa's number to know there's no Mary. The decoder then writes straight into the codec's frames (the second longword of each is the volume), and the ring is two halves of seven MP3 frames, as OCNT has 16 bits; `sounds` in `decode.dsp` tells the port which half is next between the parts of a job. 24,000 and 12,000 Hz aren't among the codec's rates.
- AmigaDOS reads a block at a time, at 2.8 ms each, unless a read begins on a whole block: a file with an ID3 tag of 45 bytes made gaps every four seconds. DSPlayer now reads whole blocks.
- Keeping up (measured 28 Dec 2026, a 20 ms frame): a song in DSPlayer took 19.4 ms of emulating and now takes 12.3; idle went from 11.5 to about 5, and an A1200 from 10.6 to 6.9. Lisa has a short way (`plain_pixels`) for clocks with no sprite, HAM, second playfield, genlock or edge in them, and a test that it leaves everything as the long way does; Alice's turn is worked out once a clock; and the codec is looked at when its next word's due.

The A1200 (27 Dec 2026): `amiga/src/aa/` (Lisa, Gayle, the board and the machine); Alice is `agnus.rs` with `Set::Aa`, and the 68EC020 is the `m68030` crate with `Model::Ec020`. Things found the hard way:

- After a command of 256 sectors Kickstart's `scsi.device` goes on from the place the drive has left in its registers, so they must count on with each sector (`Drive::next`). When they didn't, every file read of over 128 KB was wrong, and nothing small showed it.
- A sector's bytes come off the port in order, but the words of IDENTIFY don't: they're the other way about.
- An image of one partition is given a first cylinder with an RDB (`Partition` in `amiga_machine.rs`). That cylinder isn't in the file and can't be written.
- `aa_boots` in `amiga/src/aa/tests.rs` starts one with no window (its `AA_...` settings are above it). Workbench 3.1 on PAL, DblPAL and 31 kHz screens, HAM8, Personal Paint and ImageFX have been seen on it.

Saved machines that run on the built-in Amiga are those of `machine_settings::is_built_in`: their settings are a `Chosen`, and their hard disk is the machine's own.

Kickstart 3.3's hard disk (`kick33_disk.s`) tells AmigaDOS of cylinders of as many blocks as leave 65,535 or fewer: its file system counts them in 16 bits, and with one block to a cylinder a disk over 32 MB was "Not a DOS disk". They must divide the disk exactly, as its root is at the middle of it.

# The built-in Macintosh LC, LC II, LC III, Classic II and Color Classic (0.27)

`src/mac_machine/lc.rs` (the 68020's bus), `v8.rs` (the V8 chip: memory map, video, sound, a stand-in for the second VIA), `egret.rs` (the small processor with the ADB, clock and parameter RAM), `swim.rs` and `mfm.rs` (the SWIM's other half and a PC's kind of track). `Processor` in `mac_machine.rs` is one or other of the two 68000 families. Things found the hard way:

- The ROM looks for an FPU by reading in function code 7, which has to be a bus error. Answered, System 7.5 stops with error 10.
- The stand-in VIA's registers are used by two addresses each: $F26013 and, as a real VIA would have it, $F27C13. Without the second there's no mouse.
- The Mac acknowledges the last byte of Egret's reply as well as the others. Taken for the start of a new packet, that turned up as a wrong 32-bit addressing flag in the parameter RAM.
- The drive's line 8 for a PC's kind of disk is the index, low for a moment as each turn begins. The driver begins to write a track at it, and gives -83 without it; high and low the wrong way round is -75, as it's the same line it looks at for the drive being ready.
- A SuperDrive must have finished a step a millisecond after it's told; the driver doesn't wait the older ones' time, and says -75.
- A bare volume isn't enough to start from on SCSI: `mac_drive.rs` puts our driver and map before one.
- Bit 5 of the V8's memory register says there are 2 MB on the board. Without it (4 MB soldered in, as on the LC II) the board's last 2 MB turn up at 8 MB when the memory is full.
- The models tell their ROM which they are on VIA port A: $D5 for the LC and LC II, $93 for the Classic II, $83 for the Color Classic.
- The Classic II's picture is in main memory at $9F9A80 (as the V8 sees it), 1 for black, and has no palette.
- With the 68030, low memory is where the MMU says. The panel's peeks go through it (`Mac::peek_word`, `Cpu::look_up`), which mustn't mark pages as used.
- The Color Classic has Cuda in Egret's place: both lines active low, the acknowledge line changing over for each byte rather than pulsing. After the Mac's own packet the one interrupt that follows *is* the byte that begins the answer. With a separate one before it every read came back empty, and the ROM jumped to 0 much later.
- Its sound can't be switched off: the ROM waits for the buffer without setting a mode.
- It really has a SWIM 2. Ours gives it the SWIM of the others, which its ROM and System 7.5.3 take; the brightness registers at $50F18000 are left out.
- The LC III's Sonora is in `v8.rs` too (`sonora`). The ROM knows the Mac by the long at $5FFFFFFC, $A55A0001, which it writes to first to see that it doesn't change: a bus error there and it takes the board for an LC's and crashes.
- Sonora's memory register: the low three bits are the size of the module, 1 for 1 MB up to 6 for 32 MB, and 7 while the ROM is looking, when the board's memory and each side of the module have 16 MB each with what's there repeated in it.
- Its video at $50F28000: +0 bit 7 is off, the low bits are the kind of screen ($6, $2, and $A for 560 x 384); +1 is the depth; +2 has the plug's three lines in bits 4 to 6, less the ones held low by bits 0 to 2, which are high after a reset. Lines have no gap between them. $E for 640 x 400 is a guess from $A: System 7.5.3 hasn't offered that mode here.
- Its sound chip says $BC at $800, and has the second channel's flags in bits 2 and 3 of $804. The ROM waits for those.
- The IWM half lets go of a byte 14 of its own clocks after it's read, which with a SWIM is 7 of the board's. With 14, the LC III's faster loop reads a byte twice and says -72 and -73. The real Sonora has only the other half (SWIM 2); ours has both, and the driver uses them as it does an LC's.

Seen on the LC (System 7.5.3): 2, 4, 6 and 10 MB (with 2 there isn't room for its extensions, as it says), both screens, 16-bit colour on the 12-inch one, typing, menus, Restart and Shut Down, and 800K and 1.4 MB floppies formatted, checked and read back in a fresh start. The LC II from 4 to 10 MB and the Classic II from 2 to 10 MB reach the Finder. The Color Classic does too, from 4 to 10 MB, and typing, Shut Down, and 800K and 1.4 MB floppies read and formatted were right on it. The LC III reaches it with 4, 8, 12, 20 and 36 MB, from both of its ROMs, with 256 colours, thousands on the 12-inch screen and 560 x 384; it reads and formats 800K and 1.4 MB floppies. Virtual memory works on the LC II and LC III (System 7.5.3, 8 MB, a second disk to keep it on: 11 and 13 MB in all, with 32-bit addressing on); only as far as the Finder and About This Macintosh. None has been compared with a real one.

# The built-in Macintosh SE/30 (0.27)

`src/mac_machine/glue.rs` (its memory map, second VIA and video), `asc.rs` (the first Apple Sound Chip), `mac_video.s` (the video's own ROM), `adb.rs` and the clock chip of the SE, and the 68030 with its 68882. Things found the hard way:

- Its screen is a NuBus card as far as the ROM knows, in slot $E, with a declaration ROM and a driver. Apple's is in a chip of its own, so `mac_video.s` is ours, written from Designing Cards and Drivers. `glue.rs` assembles it and adds the format block with its sum.
- The directory's offset in the format block has only 24 bits; with the top byte $FF the Slot Manager says -307.
- The driver's directory needs an entry for the 68020 (2) as well as the 68000 (1): the ROM looks for its own processor's, and without one it's a bus error soon after.
- `$8040(a1)` is a negative displacement on the 68000 family, so the page's offset is added.
- The driver makes VIA 1's PB6, which lets the video interrupt, an output. The ROM leaves it an input, and then no slot interrupt comes: the pointer never moves, though the rest works.
- The two banks of RAM have the room the second VIA's PA6 and PA7 say, and come round again after both together. The ROM finds the end of memory by that: with only the second repeating, 8 MB was 20.
- The serial chip has to rest for 2.2 microseconds between uses, and the board makes the processor wait for it (the Guide to the Macintosh Family Hardware says so). The ROM counts how often it can be read (TimeSCCDB, $D02), and the floppy's driver times the gap before a sector's data by that count, with a loop that reads VIA 1. Without the rest, a sector written to a 1.4 MB disk began inside the old one: -72.
- A VIA answers the 68020 and 68030 once in each of its own clocks, if asked by the time that goes high (`via_wait` in `lc.rs`). That's worked out from what the driver needs, not from a document: with the 68000's longer wait the write still began two bytes late, and left scraps of the old mark: -71.
- 8 MB is all that's offered, as the ROM is for 24-bit addresses and more needs MODE32.

Seen: 1, 2, 4, 5 and 8 MB measured right; System 6.0.3, 6.0.8, 7.0 and 7.0.1 from a floppy and 7.5.3 from a hard disk to the Finder; the start-up sound and the alert; menus, Restart and Shut Down; an 800K floppy read, and 800K and 1.4 MB ones formatted. Not compared with a real one.

# The built-in Macintosh IIci (0.27)

It's in `v8.rs` as well (`asc` is there only for it), as the LC's V8 was made from its two chips, the RBV and the MDU; the keyboard, clock and sound chip are the SE/30's. Things found the hard way:

- Its VIA 1 has bits 6, 4, 2 and 1 of port A as 1, 0, 1, 1, which is how the ROM knows it.
- The banks of RAM are at 0 and $04000000, and the ROM brings them together with the MMU. The picture is at 0 in the first, which the ROM has at $FB000000, so what's physically at the bottom isn't low memory: look through `Mac::peek_word`.
- The interrupt at a picture's end is a line that goes up again by itself as the next begins. System 7.5.3 waits for it to go up and then down with interrupts off, and if it's held until acknowledged that's for ever.
- The colour table's registers are 4 bytes apart (address, data, mask), and a dot's bits are the bottom ones of its number there with ones above them. On the V8 they're the top ones.
- The portrait screen has one wire, blue's, and its greys are what's in that column.

Seen: System 7.5.3 from a hard disk to the Finder with 4, 5, 8, 16, 20 and 32 MB; 2, 4, 16 and 256 colours, and 2 and 16 greys on the portrait screen; 6.0.8 and 7.0 from a floppy (6.0.3 says it's too old for this Mac, and it is); 800K and 1.4 MB floppies formatted; the start-up sound and the alert; Restart and Shut Down. Not compared with a real one.

## The AAA Programming Manual (29 Dec 2026)

`data/aaa-manual/`: README, 19 chapters, `images/`, and `examples/`, in the program as the How To Code guides are (`src/aaa_manual.rs`, build.rs). `web/tools/make-howtocode.py` puts it on the website too.

The public demo disk is `examples/aaa-demo-disk/` (its `build.sh` makes it from the starters, with a boot block of our own; the release workflow adds it to the downloads). Build it again when `amiga_aaa_tests.s`, `amiga_aaa_boing.s` or `amiga_bench.s` changes. AAADoom is GPL, so it's at github.com/jolyonralph/aaadoom and none of it is here.

- Our own words throughout. Facts from Commodore's description, what's chosen marked **(chosen)** and listed in chapter 19. **When a choice in `amiga/src/aaa` changes, or something that isn't emulated is built, chapters 17 and 19 change too.** It says only what a program can see of Kickstart 3.3, which is what `kick33-spec/SPEC.md` says.
- Chapter 15's numbers are what `ch15_timing.s` sends to the serial port (9600), in lines of 31.8 microseconds. Run it again after a change to the bus, the blitter or the processors.
- `src/aaa_manual/tests.rs` loads each hardware example's hunks and starts it at `Bare` in start.i, four bytes in, with no ROM, and looks at the picture. The system's examples are only assembled there; they've been run on 3.3 (and `ch05` on an A1200 with 3.1) with `amirun`, and `ch13` with a mixed disc.
- `ch14_dsp.s` holds `ch14_rings.dsp` assembled for $5003F220; a test compares them. The 13 longwords before it copy it into the DSP's own memory.
- The pictures are `amirun`'s, made twice as high where the display is a television's. None shows the Shell, which has Commodore's words on it.
- BLTFUNCX's upper byte, which we don't check whole: $43 is 8 bits to a pixel, $84 is 16, $08, $11, $22 and $05 the rest. The AAA Tests had $83 until this.

## TFMX songs (30 Dec 2026)

`src/chiptune/tfmx.rs` plays them as chip music: `Sequencer` is the engine and `Paula` the chip, with eight channels. Written from Jonathan H. Pickard's description (which may only be passed on whole, so it isn't here) and from what the original replay routines tell the sound chip, never from their code or from other players', which are GPL.

- The samples are in another file, so whoever has a path passes the bytes through `chiptune::with_its_samples(path, bytes)`, which joins the two as a `TFHD` file. Without them a song says what's in it but doesn't play.
- `.tfm` isn't taken for a song: it's TeX's font measurements.
- Of 176 four-voice songs compared, 169 agree at every tick; the rest are a fade a tick out, one tick of one instrument, or a register shown before it's set. What the two kinds do differently is in the comments and in `tfmx_tests.rs`, whose expected numbers came from the originals.
- Seven voices: a tick is `1 + max(x, -32) / 100` of the plain one. The four mixed voices are played as channels of their own, not mixed to eight bits at the Amiga's rate.
- To compare: `songs_to_compare` and `sounds_to_compare` with LIMONITER_TFMX, a list of `mdat|smpl|song|ticks|out`. The songs are in testmedia's `tfmx` folder (their authors' own, never published).

## OctaMED songs (30 Dec 2026)

`src/tracker/load_med.rs` makes a `Song` of MMD0 to MMD3, `med_synth.rs` runs the synth sounds' two programs, and the player has OctaMED's own effects (`Fx::Bpm`, `Again`, `DeepVibrato`, `SetPitch`, `OffsetPart`, `SynthJump`). The layout is from Teijo Kinnunen's description (public domain); MMD2 and MMD3, and what players do, from OpenMPT's reader, whose licence is in `data/openmpt-license.txt` and Part 3f of the notices.

- The player's tempo is a fraction now (`Player::tempo`, f64), because OctaMED's fall between whole beats and go past 255: `Song::tempo_16ths` and `Fx::Bpm` hold them. `Song::tempo` is still the nearest a byte can say.
- Slides run on the first tick too (`fast_slides`) unless the song has the flag for the others' way.
- An instrument over several octaves has its highest sample first, each of the others twice as long. The keymap holds the note played as well as the sample, so `Song::resolve` uses both for `Format::Med`, as for IT.
- Notes above B-3 come down an octave at a time on the Amiga's four channels, but not in songs SoundStudio mixes.
- FFF beside a note does nothing: the note plays.
- `load_med::plain` makes the song an .xm can hold, for LimTracker, the piano roll and AAA: one instrument for each sample used, slides on five ticks for six, speed and tempo halved past 255, blocks past 256 rows split, each channel's side in the volume column, synth sounds recorded.
- To compare: the 40 songs in testmedia's `octamed` folder (their authors' own, never published), `real_songs_are_read_and_played` with LIMONITER_MED and LIMONITER_MED_OUT, and a **current** libopenmpt. Ubuntu's 0.6.1 has an older reader that gets octave instruments and SoundStudio's songs wrong. libopenmpt cuts each tick down to a whole sample where ours rounds, so the two drift apart by a fifth of a second in a minute at most, and it goes on past FFE, the end of the song.

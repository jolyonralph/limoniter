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

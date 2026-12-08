# DATA.md: the tables the 48K Spectrum layer reads

Written by `Art::assembly()` (src/gamekit_zx/art.rs) today from the demo's art; the designer's export writes the same
tables in milestone 1c. All of it comes first in the source, from `org $8000`, in this order.

| label | size | what |
|---|---|---|
| `tile_gfx` | 256 | 32 tiles x 8 bytes, one byte a pixel row, bit 7 the left pixel, 1 = ink. Must be at $8000 (256-byte aligned). |
| `tile_attr` | 32 | one attribute a tile (INK 0-2, PAPER 3-5, BRIGHT 6, FLASH 7). Directly after `tile_gfx`, so on the same boundary + 1 page. Unused tiles: $07. |
| `room_map` | 640 | 32 x 20 tile numbers (0-31), row by row. Copied to `map` (RAM) by the game's init; the engine draws and redraws from `map`. |
| `FRAME_COUNT` (equ) | | number of sprite frames, 1 to 33 (the shifted copies must end before $FB00). |
| `frame_src` | 64 x FRAME_COUNT | a frame is 16 rows of 4 bytes: picture left, picture right, mask left, mask right. A mask bit of 1 lets the background through, 0 is opaque (a picture bit is 1 only where the mask is 0). |
| `effect_table` | 2 x effects | a word per effect: the address of its segments. |
| each effect | 4 x segments + 1 | `frames, period, step, kind` per segment (step is signed), ended by a 0 byte. kind 0 tone, 1 noise. |
| `room_title` | | 0-terminated text, the room's name (the ROM's characters, 32 to 127); the game points `room_name_ptr` at it. |
| `default_keys` (engine) | 10 | right, left, down, up, fire, each as (keyboard row port high byte, mask); a key is down when its bit reads 0. Defaults P O A Q space. Copied to `key_table` (RAM), which the game may change. `cursor_keys`, `sinclair1_keys`, `sinclair2_keys` have the same form. |

## Music (only when the release has songs: `MUSIC equ 1`)

Written by `gamekit_zx/music.rs`, after the game's own tables. Songs are chip tracker files (`.lcs`) beside the game, made
ready for the AY by `chiptrack/z80.rs` (its header comment is the song format).

| label | size | what |
|---|---|---|
| `mu_start` | 1 | the song that starts with the game (the release's music file), 255 for none |
| `mu_map` | 1 per game name | the song each name of the game's text table is for `play the music "name"`, 255 for none |
| `mu_songs` | 2 per song | the address of each song's data (`mu_song0`...) |
| `mu_songN` | | a song: header, order list, patterns, instruments and tables (`chiptrack/z80.rs`) |
| player | about 2.9K | `ay_init`, `ay_frame`, `ay_stop`, `ay_pause`, `ay_resume`, with its divider table for the machine's AY clock (`ay_divtab`, 576), `ay_amptab` (256) and `ay_vibtab` (272) |

Workspace (not on the tape; after the game's variables): `AY_WS`, `AY_WS_SIZE` (424) bytes for the player, then `mu_present`
(1 if an AY answered), `mu_on` (the M key's), `mu_key`. On a 48K `mu_present` stays 0 and the frame loop's `music_hook`
stays a RET. The hook runs before the effects each frame. The Next's effects take channel A of its first AY: they write
`ay_forces` so the song writes all its registers again next frame, and keep the song's mixer for channels B and C.

## The game supplies

`game_init` (called once, after the layer starts: copy the map, `draw_room`, set sprites, `sprite_count`, the
status variables, `status_draw`) and `game_tick` (once per 1/50 s, after `read_input`). Neither is in the tables.

## Workspace (not on the tape; labels in tail.asm)

`map` (640, 256-aligned), `sprites` (10 entries of 8 bytes, 256-aligned), the variables from `VARS` (including 64
bytes `game_vars` for the game), then `shifted` (768 bytes a frame). Sprite entry: state (bit 0 shown, bit 1 drawn by
the engine), x (0-240), y (0-144), frame, colour ($FF = the cell's ink, else ink / BRIGHT / FLASH bits), drawn x,
drawn y (engine), the game's own byte. Input is `input_bits` (Kempston layout: bit 0 right, 1 left, 2 down, 3 up,
4 fire) and `input_new` (bits that came on this tick).

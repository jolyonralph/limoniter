; ============================================================================================================
; Limoniter game kit: the ZX Spectrum Next machine layer (Z80). Apache-2.0.
;
; What it gives a game: the playfield (32 x 20 cells) on the Next's tilemap (40 x 32 tiles of 8 x 8 pixels, 4 bits a
; pixel, with their palettes), the player and actors as hardware sprites (16 x 16, 8 bits a pixel, mirrored by the
; sprite's attribute rather than stored twice), the status bar in the tilemap, input (keys, cursor keys, Kempston,
; Sinclair), sound effects on the AY chip, a border flash, and the frame loop (IM 2, one tick of the game each fiftieth
; of a second). The game's own code (the platformer and the rules interpreter, `game.asm`) is the very same Z80 the
; 48K Spectrum release runs; this layer only draws, listens and sounds differently. Everything here uses the
; Next's ports ($243B and $253B for its registers, $303B, $57 and $5B for the sprites, $FFFD and $BFFD for the AY)
; and the ordinary Z80: no Z80N instructions, so it also runs under a test model on the built-in Spectrum.
;
; Memory:   $4000 the tilemap (40 x 32 cells of tile and attribute), $4A00 the tile pictures (32 bytes a tile)
;           $8000 the tables, data and code, as the 48K release has them; the workspace follows the code
;           $FD00 the stack grows down from here; $FDFD the interrupt jump; $FE00-$FF00 the IM 2 vector table
; The ULA is switched off: the tilemap is the picture, and the colour behind it (NextReg $4A) is the border.
; ============================================================================================================

        DEVICE  ZXSPECTRUMNEXT
        org     $8000

PLAY_ROWS       equ     20              ; the playfield: rows 0 to 19 of the game's 24; the status bar is rows 20 to 23
MAP_SIZE        equ     640             ; 32 x 20 tile numbers
MAX_SPRITES     equ     10
SPR_SIZE        equ     8
MAX_TICKS       equ     5               ; ticks run to catch up after a slow frame, at most

; A sprite's entry (SPR_SIZE bytes, in `sprites`), as the game sets it:
SP_STATE        equ     0               ; bit 0: shown
SP_X            equ     1               ; pixels, 0 to 240
SP_Y            equ     2               ; pixels, 0 to 144 (the playfield is 160 high)
SP_FRAME        equ     3               ; which frame of the game's pictures (`frame_pat` says which pattern, mirrored or not)
SP_COLOUR       equ     4               ; (the 48K release's; the Next's colours are in the patterns)
SP_OX           equ     5
SP_OY           equ     6
SP_USER         equ     7               ; the game's own byte

; Input bits, as a Kempston joystick has them:
IN_RIGHT        equ     0
IN_LEFT         equ     1
IN_DOWN         equ     2
IN_UP           equ     3
IN_FIRE         equ     4

; Input sources, bits of input_mode:
SRC_KEYS        equ     0
SRC_CURSOR      equ     1
SRC_KEMPSTON    equ     2
SRC_SINCLAIR1   equ     3
SRC_SINCLAIR2   equ     4

STACK_TOP       equ     $FD00
IM2_TABLE       equ     $FE00
IM2_JUMP        equ     $FDFD

; The status bar's layout (row, column) in the game's 32 x 24 cells, as the shared status code draws it:
STATUS_SCORE_AT equ     20*256+0
STATUS_LIVES_AT equ     20*256+20
STATUS_NAME_AT  equ     21*256+0
STATUS_AIR_AT   equ     22*256+0

; The Next's ports and registers.
PORT_REG        equ     $243B           ; the register number; the value goes to $253B
PORT_SPRITE     equ     $303B           ; the sprite slot: its attributes, and where its pattern goes
PORT_ATTR       equ     $57             ; sprite attributes, four bytes each
PORT_PATTERN    equ     $5B             ; sprite patterns, 256 bytes each (16 x 16 at 8 bits a pixel)
PORT_AY_SELECT  equ     $FFFD
PORT_AY_DATA    equ     $BFFD
NR_SPEED        equ     $07
NR_PERIPH3      equ     $08
NR_SPRITE_LAYERS equ    $15
NR_PALETTE_INDEX equ    $40
NR_PALETTE_8    equ     $41
NR_PALETTE_CTRL equ     $43
NR_PALETTE_9    equ     $44
NR_FALLBACK     equ     $4A
NR_ULA_CTRL     equ     $68
NR_TILEMAP_CTRL equ     $6B
NR_TILEMAP_ATTR equ     $6C
NR_TILEMAP_BASE equ     $6E
NR_TILEDEFS_BASE equ    $6F

; Where the screen is: the tilemap is 40 x 32 tiles (320 x 256 pixels); the playfield is 32 x 20 of them with 4
; columns and 2 rows before it, the status bar the rows after it (the game's own rows 20 to 23).
TILEMAP         equ     $4000
TILE_DEFS       equ     $4A00
TOP_ROW         equ     2
LEFT_COL        equ     4
SPR_X0          equ     32              ; a sprite's coordinates are the screen's: the playfield starts at (32, 16)
SPR_Y0          equ     16

; The tiles: a tile kind is its own tile (0 to 31); then the status bar's air bar (0 to 8 pixels lit), the clear tile
; (every pixel transparent, for the margins) and the letters (ASCII 32 to 127 at T_FONT + 0 to 95).
T_BAR           equ     32
T_CLEAR         equ     41
T_FONT          equ     128
TEXT_PALETTE    equ     8               ; the letters' palettes 8 to 15 are ink colours 0 to 7 on black


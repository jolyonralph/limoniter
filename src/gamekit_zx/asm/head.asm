; ============================================================================================================
; Limoniter game kit: the 48K ZX Spectrum machine layer (Z80). Apache-2.0.
;
; What it gives a game: the playfield (32 x 20 cells, each a tile and its attribute) with the status bar under it
; (rows 20 to 23), flicker-free 16x16 masked sprites (pre-shifted at start-up), input (keys, cursor keys, Kempston,
; Sinclair), beeper effects, a border flash, and the frame loop (IM 2, one tick of the game each fiftieth of a
; second, drawing after the interrupt). The game supplies GAME_INIT and GAME_TICK, and the data tables (DATA.md).
;
; Memory:   $4000-$5AFF screen            $8000 tiles, tables, data, then the code
;           workspace (map, sprites, variables) and the shifted sprites follow the code, none of it on the tape
;           $FD00 the stack grows down from here; $FDFD the interrupt jump; $FE00-$FF00 the IM 2 vector table
; Code and tables run from $8000, above the contended RAM ($4000-$7FFF), so the beam doesn't slow them.
; ============================================================================================================

        org     $8000

SCREEN          equ     $4000
ATTRS           equ     $5800
PLAY_ROWS       equ     20              ; the playfield: rows 0 to 19; the status bar is rows 20 to 23
MAP_SIZE        equ     640             ; 32 x 20 tile numbers
MAX_TILES       equ     32
MAX_SPRITES     equ     10
SPR_SIZE        equ     8
CELL_QUEUE_SIZE equ     32
MAX_TICKS       equ     5               ; ticks run to catch up after a slow frame, at most

; A sprite's entry (SPR_SIZE bytes, in `sprites`):
SP_STATE        equ     0               ; bit 0: shown; bit 1: drawn (set by the engine)
SP_X            equ     1               ; pixels, 0 to 240
SP_Y            equ     2               ; pixels, 0 to 144 (the playfield is 160 high)
SP_FRAME        equ     3               ; which frame of the sprite sheet
SP_COLOUR       equ     4               ; $FF: the cell's own ink; else ink (bits 0-2), BRIGHT (6), FLASH (7)
SP_OX           equ     5               ; where it was drawn (set by the engine)
SP_OY           equ     6
SP_USER         equ     7               ; the game's own byte

; Input bits, as a Kempston joystick has them:
IN_RIGHT        equ     0
IN_LEFT         equ     1
IN_DOWN         equ     2
IN_UP           equ     3
IN_FIRE         equ     4

; Input sources, bits of input_mode:
SRC_KEYS        equ     0               ; the key table (Q A O P and space unless changed)
SRC_CURSOR      equ     1               ; Caps Shift with 5 6 7 8, and 0 for fire
SRC_KEMPSTON    equ     2
SRC_SINCLAIR1   equ     3               ; the keys 6 7 8 9 0
SRC_SINCLAIR2   equ     4               ; the keys 1 2 3 4 5

STACK_TOP       equ     $FD00
IM2_TABLE       equ     $FE00           ; 257 bytes of $FD, so any byte on the bus finds the jump
IM2_JUMP        equ     $FDFD
BURST           equ     4000            ; T-states of beeper a frame, at most


; The status bar's layout (row, column), as the bar draws it:
STATUS_SCORE_AT equ     20*256+0        ; "SCORE" then five digits
STATUS_LIVES_AT equ     20*256+20       ; "LIVES" then a digit
STATUS_NAME_AT  equ     21*256+0        ; the room's name
STATUS_AIR_AT   equ     22*256+0        ; "AIR" then the bar, 28 cells

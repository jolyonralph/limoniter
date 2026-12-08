
; ============================================================================================================
; The workspace: after the code, not on the tape. The map and the sprite table sit on 256-byte boundaries.
; ============================================================================================================
code_end:
WS              equ     (code_end+255) & $FF00
map             equ     WS                      ; the room's tile numbers, 32 x 20, row by row ($300 reserved)
MAP_HI          equ     map >> 8
sprites         equ     WS+$300                 ; MAX_SPRITES entries of SPR_SIZE
SPRITES_HI      equ     sprites >> 8
VARS            equ     WS+$400

frames          equ     VARS                    ; word: interrupts so far
ticks_done      equ     frames+2                ; byte: game ticks run (counts frames; the low byte)
slow_frames     equ     ticks_done+1            ; word: frames that ran more than one tick (the drawing was late)
port_fe         equ     slow_frames+2           ; last byte written to port $FE: border and speaker
border_base     equ     port_fe+1
flash_left      equ     border_base+1
flash_colour    equ     flash_left+1
input_mode      equ     flash_colour+1
input_bits      equ     input_mode+1            ; this tick's input, as a Kempston joystick: bit 0 right ... bit 4 fire
input_prev      equ     input_bits+1
input_new       equ     input_prev+1            ; pressed this tick and not the one before
colour_mode     equ     input_new+1             ; 0: sprites take the cell's ink; 1: their own (SP_COLOUR)
key_table       equ     colour_mode+1           ; 5 x (port high byte, mask): right, left, down, up, fire
sprite_count    equ     key_table+10            ; how many entries of `sprites` are in use
cell_count      equ     sprite_count+1
cell_overflow   equ     cell_count+1
txt_row         equ     cell_overflow+1
txt_col         equ     txt_row+1
txt_attr        equ     txt_col+1
score           equ     txt_attr+1              ; word
lives           equ     score+2
air             equ     lives+1                 ; 0 to 224: the bar's length in pixels
status_dirty    equ     air+1                   ; set by the game when score, lives or air changed
room_name_ptr   equ     status_dirty+1          ; word: 0-terminated text of the room's name
fx_seg          equ     room_name_ptr+2         ; word: the next segment of the effect playing
fx_left         equ     fx_seg+2                ; frames left in this segment; 0: silent
fx_period       equ     fx_left+1
fx_step         equ     fx_period+1
fx_kind         equ     fx_step+1               ; 0 tone, 1 noise
noise_seed      equ     fx_kind+1
music_hook      equ     noise_seed+1            ; 3 bytes: RET, or JP to a music player's per-frame routine
fp_row          equ     music_hook+3
fp_col          equ     fp_row+1
fp_rows         equ     fp_col+1
fp_cols         equ     fp_rows+1
fp_cc           equ     fp_cols+1
ps_src          equ     fp_cc+1                 ; the shifting at start-up
ps_dst          equ     ps_src+2
ps_left         equ     ps_dst+2
ps_shift        equ     ps_left+1
ps_tmp          equ     ps_shift+1              ; 6 bytes
rd_k            equ     ps_tmp+6                ; the sprite being drawn: its place in draw_order
rd_x0           equ     rd_k+1                  ; the spans of cells where a sprite was, for what overlaps it
rd_x1           equ     rd_x0+1
rd_y0           equ     rd_x1+1
rd_y1           equ     rd_y0+1
draw_order      equ     rd_y1+1                  ; MAX_SPRITES bytes: sprite offsets, nearly top to bottom
cell_queue      equ     draw_order+MAX_SPRITES  ; CELL_QUEUE_SIZE x (row, column)
game_vars       equ     cell_queue+CELL_QUEUE_SIZE*2    ; GAME_VARS_SIZE bytes for the game (64 for the demo)
vars_end        equ     game_vars+GAME_VARS_SIZE
        if      MUSIC
AY_WS           equ     vars_end                ; the music player's workspace, and the music's own variables
vars_music_end  equ     AY_WS+AY_WS_SIZE+MU_VARS_SIZE
        else
vars_music_end  equ     vars_end
        endif

shifted         equ     (vars_music_end+255) & $FF00  ; FRAME_COUNT x 768 bytes: each frame at 8 shifts, 16 rows of 6
SHIFTED_HI      equ     shifted >> 8
shifted_end     equ     shifted+FRAME_COUNT*768

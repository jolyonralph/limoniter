
; ============================================================================================================
; The workspace: after the code, not in the file. The map sits on a 256-byte boundary, as the game's code expects.
; ============================================================================================================
code_end:
WS              equ     (code_end+255) & $FF00
map             equ     WS                      ; the room's tile numbers, 32 x 20, row by row ($300 reserved)
MAP_HI          equ     map >> 8
sprites         equ     WS+$300                 ; MAX_SPRITES entries of SPR_SIZE
VARS            equ     WS+$400

frames          equ     VARS                    ; word: interrupts so far
ticks_done      equ     frames+2                ; byte: game ticks run (counts frames; the low byte)
slow_frames     equ     ticks_done+1            ; word: frames that ran more than one tick
border_base     equ     slow_frames+2
flash_left      equ     border_base+1
flash_colour    equ     flash_left+1
input_mode      equ     flash_colour+1
input_bits      equ     input_mode+1            ; this tick's input, as a Kempston joystick: bit 0 right ... bit 4 fire
input_prev      equ     input_bits+1
input_new       equ     input_prev+1            ; pressed this tick and not the one before
key_table       equ     input_new+1             ; 5 x (port high byte, mask): right, left, down, up, fire
sprite_count    equ     key_table+10            ; how many entries of `sprites` are in use
cell_overflow   equ     sprite_count+1          ; set by the game: the whole room is drawn at the next render
txt_row         equ     cell_overflow+1
txt_col         equ     txt_row+1
txt_attr        equ     txt_col+1               ; a Spectrum attribute: its ink picks the letters' colour
score           equ     txt_attr+1              ; word
lives           equ     score+2
air             equ     lives+1                 ; 0 to 224: the bar's length in pixels
status_dirty    equ     air+1                   ; set by the game when score, lives or air changed
room_name_ptr   equ     status_dirty+1          ; word: 0-terminated text of the room's name
fx_seg          equ     room_name_ptr+2         ; word: the next segment of the effect playing
fx_left         equ     fx_seg+2                ; frames left in this segment; 0: silent
fx_period       equ     fx_left+1               ; word: the AY's tone period, or the noise's
fx_step         equ     fx_period+2             ; word: added to the period each frame
fx_kind         equ     fx_step+2               ; 0 tone, 1 noise
fx_vol          equ     fx_kind+1
music_hook      equ     fx_vol+1                ; 3 bytes: RET, or JP to a music player's per-frame routine
fp_cc           equ     music_hook+3
game_vars       equ     fp_cc+1                 ; GAME_VARS_SIZE bytes for the game
vars_end        equ     game_vars+GAME_VARS_SIZE
        if      MUSIC
AY_WS           equ     vars_end                ; the music player's workspace, and the music's own variables
vars_music_end  equ     AY_WS+AY_WS_SIZE+MU_VARS_SIZE
        else
vars_music_end  equ     vars_end
        endif


; ============================================================================================================
; Start-up, the interrupt and the frame loop.
;
; IM 2, not IM 1: the ROM's interrupt scans the keyboard and needs its system variables, which a game that owns
; the machine has no use for. The interrupt only counts frames. Drawing waits for it with HALT, so it begins as the
; beam starts a frame, with the whole top border (14,336 T-states) before the first line of the playfield; the
; game's ticks run after the drawing, while the beam is on its way down. A tick is always a fiftieth of a
; second: if a frame's work ran over, the next HALT waits for the following interrupt (the drawing goes to 25 Hz)
; and two ticks run before it, so the game keeps its speed and its tick-for-tick behaviour.
; ============================================================================================================

entry_point:
        ent
        di
        ld      sp,STACK_TOP
        call    init_runtime
        call    game_init
        ld      a,(frames)
        ld      (ticks_done),a
        ei
        jp      main_loop

isr:
        push    af
        push    hl
        ld      hl,(frames)
        inc     hl
        ld      (frames),hl
        pop     hl
        pop     af
        ei
        reti

main_loop:
frame_done:
        nop                             ; (the tests time the frame's work to here)
        halt                            ; the interrupt: a frame begins
        call    render                  ; erase the sprites, redraw the cells that changed, draw the sprites
after_render:
        call    status_update
        call    music_hook              ; the music first: an effect on the AY (the Next's) is written over it
        call    sound_frame
        call    border_tick
        ld      a,(frames)
        ld      hl,ticks_done
        sub     (hl)                    ; the ticks due: one per interrupt since the last
        jr      nz,.some
        inc     a
.some:  ld      c,0                     ; C: 1 if more were due than we'll run
        cp      MAX_TICKS+1
        jr      c,.fits
        ld      a,MAX_TICKS
        inc     c
.fits:  ld      b,a
        cp      2
        jr      c,.run
        ld      hl,(slow_frames)
        inc     hl
        ld      (slow_frames),hl
.run:   push    bc
        call    frame_tick
        pop     bc
        ld      hl,ticks_done
        inc     (hl)
        djnz    .run
        bit     0,c
        jr      z,main_loop
        ld      a,(frames)              ; far behind: the ticks not run are given up
        ld      (ticks_done),a
        jr      main_loop

; The input, then the game's own tick.
frame_tick:
        call    read_input
        jp      game_tick

; ============================================================================================================
; Input: the keys, the cursor keys (Caps Shift held), Kempston, the Sinclair joysticks; which are looked at is
; input_mode. The result is input_bits as a Kempston joystick reports it, input_new the bits that just came on.
; Each table is 5 x (port high byte, mask) for right, left, down, up, fire; a key is down when its bit is 0.
; ============================================================================================================
read_input:
        ld      a,(input_bits)
        ld      (input_prev),a
        ld      a,(input_mode)
        ld      e,a
        ld      c,0                     ; C collects the bits
        bit     SRC_KEYS,e
        jr      z,.no_keys
        ld      hl,key_table
        call    scan_table
        or      c
        ld      c,a
.no_keys:
        bit     SRC_CURSOR,e
        jr      z,.no_cursor
        ld      a,$FE                   ; Caps Shift is the key at the start of the first row
        in      a,($FE)
        and     1
        jr      nz,.no_cursor
        ld      hl,cursor_keys
        call    scan_table
        or      c
        ld      c,a
.no_cursor:
        bit     SRC_SINCLAIR1,e
        jr      z,.no_s1
        ld      hl,sinclair1_keys
        call    scan_table
        or      c
        ld      c,a
.no_s1: bit     SRC_SINCLAIR2,e
        jr      z,.no_s2
        ld      hl,sinclair2_keys
        call    scan_table
        or      c
        ld      c,a
.no_s2: bit     SRC_KEMPSTON,e
        jr      z,.done
        in      a,($1F)
        cp      $20                     ; nothing there reads as $FF or has high bits: it isn't a joystick
        jr      nc,.done
        or      c
        ld      c,a
.done:  ld      a,c
        ld      (input_bits),a
        ld      b,a
        ld      a,(input_prev)
        cpl
        and     b
        ld      (input_new),a
        ret

; HL = a table: returns A = the bits of the five whose key is down. Keeps C and E.
scan_table:
        ld      d,0
        ld      b,5
        push    bc
        ld      b,1                     ; B: the bit for the key being looked at
        ld      c,5
.key:   ld      a,(hl)
        inc     hl
        in      a,($FE)
        and     (hl)
        inc     hl
        jr      nz,.up
        ld      a,d
        or      b
        ld      d,a
.up:    sla     b
        dec     c
        jr      nz,.key
        pop     bc
        ld      a,d
        ret

default_keys:   db      $DF,$01, $DF,$02, $FD,$01, $FB,$01, $7F,$01     ; P O A Q SPACE
cursor_keys:    db      $EF,$04, $F7,$10, $EF,$10, $EF,$08, $EF,$01     ; 8 5 6 7 0
sinclair1_keys: db      $EF,$08, $EF,$10, $EF,$04, $EF,$02, $EF,$01     ; 7 6 8 9 0
sinclair2_keys: db      $F7,$02, $F7,$01, $F7,$04, $F7,$08, $F7,$10     ; 2 1 3 4 5


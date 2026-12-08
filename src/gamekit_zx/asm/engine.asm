; ============================================================================================================
; The 48K machine's own part of the engine: start-up, the border, and the beeper's effects. (The frame loop, the
; interrupt and the input, which every machine's layer shares, are in frame.asm.)
; ============================================================================================================

init_runtime:
        ld      hl,WS                   ; the workspace, from the map to the last variable, to zero
        ld      de,WS+1
        ld      bc,vars_end-WS-1
        ld      (hl),0
        ldir
        ld      hl,IM2_TABLE            ; the vector table, and the jump it finds
        ld      de,IM2_TABLE+1
        ld      bc,256
        ld      (hl),IM2_JUMP & 255
        ldir
        ld      a,$C3
        ld      (IM2_JUMP),a
        ld      hl,isr
        ld      (IM2_JUMP+1),hl
        ld      a,IM2_TABLE >> 8
        ld      i,a
        im      2
        ld      hl,default_keys
        ld      de,key_table
        ld      bc,10
        ldir
        ld      a,1<<SRC_KEYS | 1<<SRC_CURSOR | 1<<SRC_KEMPSTON
        ld      (input_mode),a
        ld      a,1
        ld      (colour_mode),a
        ld      a,$C9                   ; RET: no music
        ld      (music_hook),a
        ld      a,$A5
        ld      (noise_seed),a
        ld      hl,draw_order           ; the sprites in their own order to start with
        xor     a
        ld      b,MAX_SPRITES
.order: ld      (hl),a
        inc     hl
        add     a,SPR_SIZE
        djnz    .order
        call    prepare_sprites
        ld      hl,SCREEN               ; a black screen, white ink
        ld      de,SCREEN+1
        ld      bc,6143
        ld      (hl),0
        ldir
        ld      hl,ATTRS
        ld      de,ATTRS+1
        ld      bc,767
        ld      (hl),7
        ldir
        xor     a
        ld      (border_base),a
        jp      set_border

; Sets the border colour (A, 0 to 7), keeping the speaker bit.
set_border:
        and     7
        ld      c,a
        ld      a,(port_fe)
        and     $F8
        or      c
        ld      (port_fe),a
        out     ($FE),a
        ret

; The border a colour, for good: A = colour.
set_border_base:
        ld      (border_base),a
        jr      set_border

; The border a colour for some frames, then back to what it was: A = colour, B = frames.
flash_border:
        ld      (flash_colour),a
        ld      a,b
        ld      (flash_left),a
        ld      a,(flash_colour)
        jr      set_border

border_tick:
        ld      a,(flash_left)
        and     a
        ret     z
        dec     a
        ld      (flash_left),a
        jr      z,.end
        ld      a,(flash_colour)
        jr      set_border
.end:   ld      a,(border_base)
        jr      set_border

; ============================================================================================================
; Beeper effects. An effect is a list of segments (frames, period, step, kind) ended by a 0: for that many
; frames the speaker is toggled, once a frame, for about BURST T-states at a half-period of 13 x period + 48
; T-states (+ 125 for noise), the period moving by `step` each frame. Kind 0 is a tone, 1 is noise (the speaker's
; level taken from a shift register). Sound costs nothing but those bursts, and only while an effect plays.
; `effect_table` is a word for each effect, the address of its segments.
; ============================================================================================================
play_effect:                            ; A = the effect's number
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,effect_table
        add     hl,de
        ld      a,(hl)
        inc     hl
        ld      h,(hl)
        ld      l,a
        ld      (fx_seg),hl
next_segment:
        ld      hl,(fx_seg)
        ld      a,(hl)
        and     a
        jr      z,.end
        ld      (fx_left),a
        inc     hl
        ld      a,(hl)
        ld      (fx_period),a
        inc     hl
        ld      a,(hl)
        ld      (fx_step),a
        inc     hl
        ld      a,(hl)
        ld      (fx_kind),a
        inc     hl
        ld      (fx_seg),hl
        ret
.end:   xor     a
        ld      (fx_left),a
        ret

sound_frame:
        ld      a,(fx_left)
        and     a
        ret     z
        ld      a,(fx_period)
        ld      c,a                     ; C = the half-period
        ld      l,a                     ; DE = 13 x period + the loop's other T-states
        ld      h,0
        add     hl,hl
        add     hl,hl                   ; 4p
        ld      d,h
        ld      e,l
        add     hl,hl                   ; 8p
        add     hl,de                   ; 12p
        ld      e,c
        ld      d,0
        add     hl,de                   ; 13p
        ex      de,hl
        ld      a,(fx_kind)
        and     a
        ld      hl,48
        jr      z,.tone
        ld      hl,125
.tone:  add     hl,de
        ex      de,hl                   ; DE = the cost of one half-period
        ld      hl,BURST                ; HL = the T-states left to fill
        ld      a,(fx_kind)
        and     a
        ld      a,(port_fe)
        jr      nz,.noise
.t:     xor     $10                     ; 7
        out     ($FE),a                 ; 11
        ld      b,c                     ; 4
        djnz    $                       ; 13 x C - 5
        or      a                       ; 4
        sbc     hl,de                   ; 15
        jr      nc,.t                   ; 12
        jr      .sweep
.noise: ld      a,(noise_seed)
        add     a,a
        jr      nc,.nx
        xor     $1D
.nx:    ld      (noise_seed),a
        and     $10
        ld      b,a
        ld      a,(port_fe)
        and     $EF
        or      b
        out     ($FE),a
        ld      b,c
        djnz    $
        or      a
        sbc     hl,de
        jr      nc,.noise
.sweep: ld      (port_fe),a
        ld      a,(fx_step)
        ld      hl,fx_period
        add     a,(hl)
        jr      nz,.keep
        inc     a                       ; a period of 0 would be 256
.keep:  ld      (hl),a
        ld      hl,fx_left
        dec     (hl)
        ret     nz
        jp      next_segment

; ============================================================================================================
; The status bar and text, for every machine's layer: they use print_char and draw_bar, which each machine
; supplies (the 48K's draw letters from the ROM, the Next's put tiles in the tilemap). Rows 20 to 23 of the game's
; 32 x 24 cells; text is placed by row and column.
; ============================================================================================================

; The text position: B = row, C = column.
print_at:
        ld      a,b
        ld      (txt_row),a
        ld      a,c
        ld      (txt_col),a
        ret

; A 0-terminated text at HL.
print_str:
        ld      a,(hl)
        and     a
        ret     z
        inc     hl
        call    print_char
        jr      print_str

; HL as five digits, leading zeros kept.
print_dec5:
        ld      de,10000
        call    .digit
        ld      de,1000
        call    .digit
        ld      de,100
        call    .digit
        ld      de,10
        call    .digit
        ld      de,1
.digit: ld      a,'0'-1
.sub:   inc     a
        or      a
        sbc     hl,de
        jr      nc,.sub
        add     hl,de
        jp      print_char

; The status bar's fixed parts: the labels, the room's name; then the numbers.
status_draw:
        ld      a,$47
        ld      (txt_attr),a
        ld      bc,STATUS_SCORE_AT
        call    print_at
        ld      hl,txt_score
        call    print_str
        ld      bc,STATUS_LIVES_AT
        call    print_at
        ld      hl,txt_lives
        call    print_str
        ld      bc,STATUS_AIR_AT
        call    print_at
        ld      hl,txt_air
        call    print_str
        ld      a,$46
        ld      (txt_attr),a
        ld      bc,STATUS_NAME_AT
        call    print_at
        ld      hl,(room_name_ptr)
        call    print_str
        ld      a,1
        ld      (status_dirty),a

; The numbers and the bar, when the game has changed them.
status_update:
        ld      a,(status_dirty)
        and     a
        ret     z
        xor     a
        ld      (status_dirty),a
        ld      a,$4E                   ; bright yellow on blue
        ld      (txt_attr),a
        ld      bc,STATUS_SCORE_AT+6
        call    print_at
        ld      hl,(score)
        call    print_dec5
        ld      bc,STATUS_LIVES_AT+6
        call    print_at
        ld      a,(lives)
        add     a,'0'
        call    print_char
        ld      a,(air)
        ld      bc,STATUS_AIR_AT+4
        ld      de,28*256+$44           ; 28 cells, bright green on black
        jp      draw_bar

txt_score:      db      "SCORE ",0
txt_lives:      db      "LIVES ",0
txt_air:        db      "AIR",0

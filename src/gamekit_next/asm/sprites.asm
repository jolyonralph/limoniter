; ============================================================================================================
; Sprites: the hardware's. The game keeps its table (`sprites`, MAX_SPRITES entries of SPR_SIZE: state, x, y, frame);
; each frame, after the interrupt, `render` draws the room again if the game asked for it and then gives every
; hardware sprite its place. A frame of the game's is a pattern of the hardware's (`frame_pat`: its number, and bit 7
; when the sprite is drawn mirrored left to right, so a picture facing right serves facing left too).
; Sprite x is the screen's x (32 is the playfield's left edge) and y the screen's y (16 is its top).
; ============================================================================================================
render:
        ld      a,(cell_overflow)
        and     a
        jr      z,.sprites
        xor     a
        ld      (cell_overflow),a
        call    draw_room
.sprites:
        ld      bc,PORT_SPRITE
        xor     a
        out     (c),a                   ; the first sprite's slot; each four bytes written move on to the next
        ld      hl,sprites
        ld      a,(sprite_count)
        ld      d,a
        ld      e,0                     ; the sprite's number
.each:  ld      a,e
        cp      d
        jr      nc,.hide
        bit     0,(hl)                  ; shown?
        jr      z,.hide
        push    hl
        inc     hl
        inc     hl
        inc     hl
        ld      a,(hl)                  ; the frame, and its pattern
        ld      hl,frame_pat
        add     a,l
        ld      l,a
        jr      nc,.found
        inc     h
.found: ld      b,(hl)                  ; B = the pattern, with bit 7 for mirrored
        pop     hl
        inc     hl
        ld      a,(hl)                  ; x
        add     a,SPR_X0
        ld      c,0
        rl      c                       ; C = x's ninth bit
        out     (PORT_ATTR),a
        inc     hl
        ld      a,(hl)                  ; y
        add     a,SPR_Y0
        out     (PORT_ATTR),a
        ld      a,b
        rlca
        rlca
        rlca
        rlca                            ; bit 7 to bit 3: the attribute's X mirror
        and     8
        or      c
        out     (PORT_ATTR),a
        ld      a,b
        and     $3F
        or      $80                     ; visible, no fifth byte, 8 bits a pixel
        out     (PORT_ATTR),a
        ld      bc,SPR_SIZE-2
        add     hl,bc
        inc     e
        ld      a,e
        cp      MAX_SPRITES
        jr      c,.each
        ret
.hide:  xor     a
        out     (PORT_ATTR),a
        out     (PORT_ATTR),a
        out     (PORT_ATTR),a
        out     (PORT_ATTR),a
        ld      bc,SPR_SIZE
        add     hl,bc
        inc     e
        ld      a,e
        cp      MAX_SPRITES
        jr      c,.each
        ret


; ============================================================================================================
; Sprites: 16 x 16, masked, pre-shifted, drawn without flicker.
;
; The sheet (`frame_src`, FRAME_COUNT frames of 64 bytes) holds each row as picture, picture, mask, mask; a mask
; bit of 1 lets the background through. At start-up each frame is made into 8 copies, shifted right 0 to 7
; pixels, each row 3 bytes wide as mask, picture, mask, picture, mask, picture (96 bytes a shift, 768 a frame, in
; `shifted`), so drawing at any x is a lookup, not a shift.
;
; Each frame, after the interrupt (render): the cells the game changed are drawn; then, top to bottom (one bubble
; pass a frame keeps `draw_order` sorted as they move), each sprite's old place is erased by redrawing the cells
; under it from the map (so there's nothing to save, and a cell that changed is already right) and it is drawn at
; its new one. The beam is on the border for the first 14,336 T-states of the frame, and then takes 224 for each
; line, so a sprite is finished before the beam reaches it unless the sprites above it have taken too long. Colour: with colour_mode 1 a sprite whose SP_COLOUR isn't $FF gives its cells its ink
; (and BRIGHT, FLASH) over their paper; with 0, or $FF, the cell's own ink shows.
; ============================================================================================================

; The sheet made into its shifted copies.
prepare_sprites:
        ld      hl,frame_src
        ld      (ps_src),hl
        ld      hl,shifted
        ld      (ps_dst),hl
        ld      a,FRAME_COUNT
        ld      (ps_left),a
.frame: xor     a
        ld      (ps_shift),a
.shift: ld      hl,(ps_src)
        ld      de,(ps_dst)
        ld      b,16
.row:   push    bc
        push    de
        ld      de,ps_tmp               ; the row: picture 24 bits, mask 24 bits
        ldi
        ldi
        xor     a
        ld      (de),a
        inc     de
        ldi
        ldi
        ld      a,$FF
        ld      (de),a
        ld      a,(ps_shift)
        and     a
        jr      z,.write
        ld      b,a
.bit:   push    hl
        ld      hl,ps_tmp
        and     a
        rr      (hl)
        inc     hl
        rr      (hl)
        inc     hl
        rr      (hl)
        inc     hl
        scf                             ; the mask takes ones in from the left
        rr      (hl)
        inc     hl
        rr      (hl)
        inc     hl
        rr      (hl)
        pop     hl
        djnz    .bit
.write: pop     de
        ld      a,(ps_tmp+3)
        ld      (de),a
        inc     de
        ld      a,(ps_tmp)
        ld      (de),a
        inc     de
        ld      a,(ps_tmp+4)
        ld      (de),a
        inc     de
        ld      a,(ps_tmp+1)
        ld      (de),a
        inc     de
        ld      a,(ps_tmp+5)
        ld      (de),a
        inc     de
        ld      a,(ps_tmp+2)
        ld      (de),a
        inc     de
        pop     bc
        djnz    .row
        ld      (ps_dst),de
        ld      a,(ps_shift)
        inc     a
        ld      (ps_shift),a
        cp      8
        jr      c,.shift
        ld      hl,(ps_src)
        ld      de,64
        add     hl,de
        ld      (ps_src),hl
        ld      hl,ps_left
        dec     (hl)
        jp      nz,.frame
        ret

; Everything on the sprites' side of a frame: after the interrupt. The cells the game changed are drawn first. Then
; the sprites in order from the top: each one's old place is erased (its cells redrawn from the map) and it's
; drawn at its new one, so by the time the beam reaches a sprite's top line the sprite is done, and the beam never
; sees it erased. If the erase wiped part of a sprite drawn before it (they overlap), those are drawn again, in
; order, which puts back what was there (drawing a sprite over itself changes nothing).
render:
        call    flush_cells
        call    sort_pass
        ld      a,(sprite_count)
        and     a
        ret     z
        ld      b,a
        xor     a
        ld      (rd_k),a
        ld      hl,draw_order
.each:  push    bc
        push    hl
        ld      e,(hl)
        ld      d,0
        ld      ix,sprites
        add     ix,de
        bit     1,(ix+SP_STATE)
        jr      z,.draw
        res     1,(ix+SP_STATE)
        ld      b,(ix+SP_OY)
        ld      c,(ix+SP_OX)
        call    erase_footprint
        call    redraw_overlapped
.draw:  bit     0,(ix+SP_STATE)
        call    nz,draw_sprite
        ld      hl,rd_k
        inc     (hl)
        pop     hl
        inc     hl
        pop     bc
        djnz    .each
        ret

; The sprites before this one (IX, just erased) in draw_order whose cells are shared with where it was: from the
; first of them, every one drawn is drawn again. (Cells, not pixels: the erase redraws whole cells.)
redraw_overlapped:
        ld      a,(rd_k)
        and     a
        ret     z
        ld      a,(ix+SP_OX)
        call    span
        ld      a,b
        ld      (rd_x0),a
        ld      a,c
        ld      (rd_x1),a
        ld      a,(ix+SP_OY)
        call    span
        ld      a,b
        ld      (rd_y0),a
        ld      a,c
        ld      (rd_y1),a
        ld      a,(rd_k)
        ld      b,a
        ld      hl,draw_order
.find:  push    bc
        push    hl
        ld      c,(hl)
        ld      b,0
        ld      iy,sprites
        add     iy,bc
        bit     1,(iy+SP_STATE)
        jr      z,.no
        ld      a,(iy+SP_Y)             ; the quick way out: more than 23 lines away
        sub     (ix+SP_OY)
        jr      nc,.near
        neg
.near:  cp      24
        jr      nc,.no
        ld      a,(iy+SP_Y)
        call    span
        ld      a,(rd_y1)
        cp      b
        jr      c,.no
        ld      a,c
        ld      hl,rd_y0
        cp      (hl)
        jr      c,.no
        ld      a,(iy+SP_X)
        call    span
        ld      a,(rd_x1)
        cp      b
        jr      c,.no
        ld      a,c
        ld      hl,rd_x0
        cp      (hl)
        jr      c,.no
        pop     hl
        pop     bc
        jr      .redo
.no:    pop     hl
        inc     hl
        pop     bc
        djnz    .find
        ret
.redo:  push    ix
.again: push    bc
        push    hl
        ld      e,(hl)
        ld      d,0
        ld      ix,sprites
        add     ix,de
        bit     1,(ix+SP_STATE)
        call    nz,draw_sprite
        pop     hl
        inc     hl
        pop     bc
        djnz    .again
        pop     ix
        ret

; The cells a position (A, in pixels) covers: B = the first, C = the last (16 pixels reach into 2 or 3).
span:   ld      c,a
        rrca
        rrca
        rrca
        and     $1F
        ld      b,a
        ld      a,c
        add     a,15
        rrca
        rrca
        rrca
        and     $1F
        ld      c,a
        ret

; One bubble pass over draw_order, by Y: the sprites keep nearly in order as they move.
sort_pass:
        ld      a,(sprite_count)
        cp      2
        ret     c
        dec     a
        ld      b,a
        ld      hl,draw_order
        ld      d,SPRITES_HI
.cmp:   ld      a,(hl)
        add     a,SP_Y
        ld      e,a
        ld      a,(de)
        ld      c,a                     ; C = the upper one's Y
        inc     hl
        ld      a,(hl)
        add     a,SP_Y
        ld      e,a
        ld      a,(de)                  ; A = the lower one's
        cp      c
        jr      nc,.ok
        ld      a,(hl)                  ; it's above: swap them
        dec     hl
        ld      c,(hl)
        ld      (hl),a
        inc     hl
        ld      (hl),c
.ok:    djnz    .cmp
        ret

; The cells a sprite covered, from where it was drawn: B = Y, C = X. 2 or 3 columns and rows.
erase_footprint:
        ld      a,c
        and     7
        ld      a,3
        jr      nz,.c3
        dec     a
.c3:    ld      (fp_cols),a
        ld      a,b
        and     7
        ld      a,3
        jr      nz,.r3
        dec     a
.r3:    ld      (fp_rows),a
        ld      a,c
        rrca
        rrca
        rrca
        and     $1F
        ld      (fp_col),a
        ld      a,b
        rrca
        rrca
        rrca
        and     $1F
        ld      (fp_row),a
.row:   ld      a,(fp_cols)
        ld      (fp_cc),a
        ld      a,(fp_col)
        ld      c,a
.col:   ld      a,(fp_row)
        ld      b,a
        push    bc
        call    draw_cell
        pop     bc
        inc     c
        ld      hl,fp_cc
        dec     (hl)
        jr      nz,.col
        ld      hl,fp_row
        inc     (hl)
        ld      hl,fp_rows
        dec     (hl)
        jr      nz,.row
        ret

; Draws a sprite: IX = its entry.
draw_sprite:
        ld      b,(ix+SP_Y)
        ld      c,(ix+SP_X)
        ld      (ix+SP_OY),b
        ld      (ix+SP_OX),c
        set     1,(ix+SP_STATE)
        call    colour_sprite
        ld      b,(ix+SP_Y)
        ld      c,(ix+SP_X)
        ld      a,c                     ; its picture: shifted + frame x 768 + (x & 7) x 96
        and     7
        ld      e,a
        add     a,a
        add     a,e
        ld      l,a
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      a,(ix+SP_FRAME)
        ld      d,a
        add     a,a
        add     a,d
        add     a,SHIFTED_HI
        add     a,h
        ld      h,a
        push    hl
        ld      a,b                     ; its place in the bitmap
        and     $C0
        rrca
        rrca
        rrca
        or      $40
        ld      d,a
        ld      a,b
        and     7
        or      d
        ld      d,a
        ld      a,b
        rlca
        rlca
        and     $E0
        ld      e,a
        ld      a,c
        rrca
        rrca
        rrca
        and     $1F
        or      e
        ld      e,a
        pop     hl
        ld      a,c
        and     7
        jp      z,draw2
        jp      draw3

; The cells' colours under a sprite, if it has its own: IX = its entry.
colour_sprite:
        ld      a,(colour_mode)
        and     a
        ret     z
        ld      a,(ix+SP_COLOUR)
        cp      $FF
        ret     z
        ld      d,a
        ld      b,(ix+SP_Y)
        ld      c,(ix+SP_X)
        ld      a,c
        and     7
        ld      a,3
        jr      nz,.c3
        dec     a
.c3:    ld      e,a                     ; E = columns
        ld      a,b
        and     7
        ld      a,3
        jr      nz,.r3
        dec     a
.r3:    ld      (fp_rows),a
        ld      a,b                     ; HL = attributes + (y >> 3) x 32 + (x >> 3)
        and     $F8
        ld      l,a
        ld      h,0
        add     hl,hl
        add     hl,hl
        ld      a,c
        rrca
        rrca
        rrca
        and     $1F
        add     a,l
        ld      l,a
        ld      a,h
        adc     a,$58
        ld      h,a
.row:   push    hl
        ld      b,e
.col:   ld      a,(hl)
        and     $38
        or      d
        ld      (hl),a
        inc     hl
        djnz    .col
        pop     hl
        ld      bc,32
        add     hl,bc
        ld      a,(fp_rows)
        dec     a
        ld      (fp_rows),a
        jr      nz,.row
        ret

; The step to the next line of a cell's bytes, with the crossing into the next cell row or third.
        macro   next_line
        inc     d
        ld      a,d
        and     7
        jr      nz,.same
        ld      a,e
        add     a,32
        ld      e,a
        jr      c,.same
        ld      a,d
        sub     8
        ld      d,a
.same:
        endm

; One column of a masked sprite: the background AND the mask OR the picture, one byte on.
        macro   mask_col
        ld      a,(de)
        and     (hl)
        inc     hl
        or      (hl)
        inc     hl
        ld      (de),a
        inc     e
        endm

        macro   row3
        mask_col
        mask_col
        ld      a,(de)
        and     (hl)
        inc     hl
        or      (hl)
        inc     hl
        ld      (de),a
        dec     e
        dec     e
        endm

        macro   row2
        mask_col
        ld      a,(de)
        and     (hl)
        inc     hl
        or      (hl)
        inc     hl
        inc     hl
        inc     hl
        ld      (de),a
        dec     e
        endm

; The sprite at a shift that makes it 3 bytes wide: HL = its rows, DE = the bitmap.
draw3:
        rept    15
        row3
        next_line
        endr
        row3
        ret

; At a shift of 0 it's only 2 bytes wide (the shifted third column is empty).
draw2:
        rept    15
        row2
        next_line
        endr
        row2
        ret

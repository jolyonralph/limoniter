
; ============================================================================================================
; The playfield: 32 x 20 cells of 8 x 8 pixels, each a tile (0 to 31) from `map`, drawn from `tile_gfx` (8 bytes a
; tile) with its colour from `tile_attr`. The tile tables and the map are on 256-byte boundaries, so a cell's
; address in the map, the bitmap and the attributes all come from one low byte: (row & 7) x 32 + column, and the
; third of the screen, row >> 3: the map's high byte is MAP_HI + third, the bitmap's $40 + 8 x third, the
; attributes' $58 + third.
; ============================================================================================================

; Draws a cell from the map: B = row (0 to 19), C = column. Keeps nothing.
draw_cell:
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      e,a                     ; E = the cell's low byte
        ld      a,b
        rrca
        rrca
        rrca
        and     3
        ld      c,a                     ; C = the third
        add     a,MAP_HI
        ld      h,a
        ld      l,e
        ld      l,(hl)                  ; L = the tile
        ld      h,tile_attr >> 8
        ld      a,(hl)                  ; its attribute (tile_attr follows tile_gfx on the same page boundary)
        ld      b,a
        ld      a,c
        add     a,$58
        ld      d,a
        ld      a,b
        ld      (de),a
        ld      a,l
        add     a,a
        add     a,a
        add     a,a
        ld      l,a
        ld      h,tile_gfx >> 8
        ld      a,c
        add     a,a
        add     a,a
        add     a,a
        add     a,$40
        ld      d,a
        rept    7
        ld      a,(hl)
        ld      (de),a
        inc     l
        inc     d
        endr
        ld      a,(hl)
        ld      (de),a
        ret

; Draws the whole room, and its colours.
draw_room:
        ld      b,0
.row:   ld      c,0
.col:   push    bc
        call    draw_cell
        pop     bc
        inc     c
        ld      a,c
        cp      32
        jr      c,.col
        inc     b
        ld      a,b
        cp      PLAY_ROWS
        jr      c,.row
        ret

; The tile in a cell: B = row, C = column; returns A.
get_map_cell:
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      l,a
        ld      a,b
        rrca
        rrca
        rrca
        and     3
        add     a,MAP_HI
        ld      h,a
        ld      a,(hl)
        ret

; Changes a cell: B = row, C = column, A = the tile. The map changes now; the cell is drawn at the next render,
; after the sprites are erased and before they're drawn, so a sprite over it is never lost. (More than
; CELL_QUEUE_SIZE changes in a tick redraw the whole room instead.)
queue_cell:
        ld      d,a
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      l,a
        ld      a,b
        rrca
        rrca
        rrca
        and     3
        add     a,MAP_HI
        ld      h,a
        ld      (hl),d
        ld      a,(cell_count)
        cp      CELL_QUEUE_SIZE
        jr      nc,.full
        ld      e,a
        inc     a
        ld      (cell_count),a
        ld      l,e
        ld      h,0
        add     hl,hl
        ld      de,cell_queue
        add     hl,de
        ld      (hl),b
        inc     hl
        ld      (hl),c
        ret
.full:  ld      a,1
        ld      (cell_overflow),a
        ret

flush_cells:
        ld      a,(cell_overflow)
        and     a
        jr      z,.queue
        xor     a
        ld      (cell_overflow),a
        ld      (cell_count),a
        jp      draw_room
.queue: ld      a,(cell_count)
        and     a
        ret     z
        ld      b,a
        ld      hl,cell_queue
.next:  push    bc
        push    hl
        ld      b,(hl)
        inc     hl
        ld      c,(hl)
        call    draw_cell
        pop     hl
        inc     hl
        inc     hl
        pop     bc
        djnz    .next
        xor     a
        ld      (cell_count),a
        ret

; ============================================================================================================
; Text anywhere, in the ROM's own letters ($3D00, 8 bytes a character), and the status bar's bar. (print_at, print_str,
; print_dec5 and the status bar's other parts are in text.asm, which every machine's layer shares.)
; ============================================================================================================

; One character (32 to 127) at the text position, in txt_attr; the position moves on.
print_char:
        push    bc
        push    de
        push    hl
        ld      l,a
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      de,$3C00
        add     hl,de                   ; HL = the letter in the ROM
        ld      a,(txt_row)
        ld      b,a
        ld      a,(txt_col)
        ld      c,a
        ld      a,b                     ; the attribute's address
        rrca
        rrca
        rrca
        ld      e,a
        and     3
        or      $58
        ld      d,a
        ld      a,e
        and     $E0
        or      c
        ld      e,a
        ld      a,(txt_attr)
        ld      (de),a
        ld      a,b                     ; the bitmap's
        and     $18
        or      $40
        ld      d,a
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      e,a
        rept    7
        ld      a,(hl)
        ld      (de),a
        inc     hl
        inc     d
        endr
        ld      a,(hl)
        ld      (de),a
        ld      hl,txt_col
        inc     (hl)
        pop     hl
        pop     de
        pop     bc
        ret

; One cell filled: B = row, C = column, A = the byte for all 8 lines, E = the attribute.
fill_cell:
        push    af
        ld      a,b
        rrca
        rrca
        rrca
        ld      l,a
        and     3
        or      $58
        ld      h,a
        ld      a,l
        and     $E0
        or      c
        ld      l,a
        ld      (hl),e
        ld      a,b
        and     $18
        or      $40
        ld      h,a
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      l,a
        pop     af
        rept    7
        ld      (hl),a
        inc     h
        endr
        ld      (hl),a
        ret

; A bar: A = its length in pixels, B = row, C = first column, D = width in cells, E = attribute.
draw_bar:
        ld      (fp_cc),a               ; the pixels still to show
.cell:  push    bc
        push    de
        ld      a,(fp_cc)
        cp      8
        jr      c,.part
        sub     8
        ld      (fp_cc),a
        ld      a,$FF
        jr      .put
.part:  ld      b,a
        xor     a
        ld      (fp_cc),a
        ld      a,b
        and     a
        ld      a,0
        jr      z,.put
.ones:  scf                             ; B ones, shifted in from the left
        rra
        djnz    .ones
.put:   pop     de
        pop     bc
        call    fill_cell
        inc     c
        dec     d
        jr      nz,.cell
        ret


; ============================================================================================================
; The playfield and the text, on the tilemap. The tilemap is 40 x 32 cells of two bytes (the tile, then its
; attribute: the palette in the top four bits). The game's cell (row, column) is the tilemap's (row + TOP_ROW,
; column + LEFT_COL); its tile is the tile kind's number, and its palette comes from `tile_attr`. The hardware draws
; whatever the tilemap holds, so a cell changes on the screen as soon as it is written.
; ============================================================================================================

; The tilemap's address of a cell: B = row, C = column (the game's) -> HL. Keeps BC.
tm_addr:
        ld      a,b
        add     a,TOP_ROW
        ld      l,a
        ld      h,0
        ld      d,h
        ld      e,l
        add     hl,hl                   ; 2 x row
        add     hl,hl                   ; 4
        add     hl,de                   ; 5
        add     hl,hl                   ; 10
        add     hl,hl                   ; 20
        add     hl,hl                   ; 40 x row
        ld      a,c
        add     a,LEFT_COL
        ld      e,a
        ld      d,0
        add     hl,de
        add     hl,hl                   ; two bytes a cell
        ld      de,TILEMAP
        add     hl,de
        ret

; The attribute of a tile kind: A = the kind -> A. Keeps everything else.
kind_attr:
        push    hl
        ld      hl,tile_attr
        add     a,l
        ld      l,a
        jr      nc,.ok
        inc     h
.ok:    ld      a,(hl)
        pop     hl
        ret

; The map address of a cell: B = row, C = column -> HL.
map_addr:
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
        ret

; Draws a cell from the map: B = row (0 to 19), C = column. Keeps BC.
draw_cell:
        call    map_addr
        ld      a,(hl)                  ; the kind
        push    af
        call    tm_addr
        pop     af
        ld      (hl),a
        inc     hl
        call    kind_attr
        ld      (hl),a
        ret

; Draws the whole room, with its palettes: the map is 640 bytes in a row, the tilemap's rows are 40 cells apart.
draw_room:
        ld      hl,map
        ld      de,TILEMAP+(TOP_ROW*40+LEFT_COL)*2
        ld      c,PLAY_ROWS
.row:   ld      b,32
.col:   ld      a,(hl)
        inc     hl
        ld      (de),a
        inc     de
        call    kind_attr
        ld      (de),a
        inc     de
        djnz    .col
        ld      a,e                     ; the next row of the tilemap: 8 cells on from the end of this one
        add     a,16
        ld      e,a
        jr      nc,.next
        inc     d
.next:  dec     c
        jr      nz,.row
        ret

; Changes a cell: B = row, C = column, A = the tile. The map changes now, and so does the tilemap's cell.
queue_cell:
        ld      d,a
        call    map_addr
        ld      (hl),d
        push    de
        call    draw_cell
        pop     de
        ret

; ============================================================================================================
; Text anywhere, in the letters' tiles; the bar. (The shared text.asm has the rest.)
; ============================================================================================================

; One character (32 to 127) at the text position, in txt_attr's ink; the position moves on.
print_char:
        push    bc
        push    de
        push    hl
        add     a,T_FONT-32
        push    af
        ld      a,(txt_row)
        ld      b,a
        ld      a,(txt_col)
        ld      c,a
        call    tm_addr
        pop     af
        ld      (hl),a
        inc     hl
        call    text_palette
        ld      (hl),a
        ld      hl,txt_col
        inc     (hl)
        pop     hl
        pop     de
        pop     bc
        ret

; The attribute byte for letters in the ink of txt_attr: its palette, 8 to 15, in the top four bits.
text_palette:
        ld      a,(txt_attr)
        and     7
        add     a,TEXT_PALETTE
        rlca
        rlca
        rlca
        rlca
        ret

; A bar: A = its length in pixels, B = row, C = first column, D = width in cells, E = attribute. A cell is a
; bar tile with that many pixels lit, 8 for a whole one.
draw_bar:
        ld      (fp_cc),a               ; the pixels still to show
        ld      a,e
        ld      (txt_attr),a
.cell:  push    bc
        push    de
        ld      a,(fp_cc)
        cp      8
        jr      c,.part
        sub     8
        ld      (fp_cc),a
        ld      a,8
        jr      .put
.part:  ld      d,a
        xor     a
        ld      (fp_cc),a
        ld      a,d
.put:   add     a,T_BAR
        push    af
        call    tm_addr
        pop     af
        ld      (hl),a
        inc     hl
        call    text_palette
        ld      (hl),a
        pop     de
        pop     bc
        inc     c
        dec     d
        jr      nz,.cell
        ret
